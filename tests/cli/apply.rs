//! `dall apply`: semantic operations, atomicity and concurrency guards.

use crate::common::{exit_code, parse_json, project_dir, TempDir};
use crate::support::*;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use documentall::identity::{explicit_hash, explicit_nid, is_valid_nid};
use documentall::syntax::parse_str;

#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};

#[test]
fn apply_semantic_ops_set_add_remove_create_move_rename() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let adr_path = root.join("decisions/ADR-CARD-2.dall");
    let original = fs::read(&fr_path).unwrap();
    let original_text = String::from_utf8(original.clone()).unwrap();
    let original_nid = {
        let node = parse_str("requirements/FR-07.dall", &original_text).unwrap();
        explicit_nid(&node).unwrap().to_string()
    };
    let original_hash = {
        let node = parse_str("requirements/FR-07.dall", &original_text).unwrap();
        explicit_hash(&node).unwrap().to_string()
    };

    // set dry-run + write (bare enum field).
    let set_ops = write_ops(
        root,
        "set.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let set_arg = set_ops.to_string_lossy().into_owned();
    let dry = run(root, &["apply", "--dry-run", "--ops", &set_arg, "--json"]);
    assert_eq!(
        exit_code(&dry),
        0,
        "{}",
        String::from_utf8_lossy(&dry.stdout)
    );
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["data"]["dry_run"], true);
    assert_eq!(
        dry_json["data"]["changed_files"][0],
        "requirements/FR-07.dall"
    );
    let diff = dry_json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("-  priority: must"));
    assert!(diff.contains("+  priority: should"));
    assert_eq!(fs::read(&fr_path).unwrap(), original);

    // Invalid ops (unknown field, reserved nid, many set) reject without writing.
    for bad in [
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "missing_field", "value": {"kind": "string", "text": "x"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "_hash", "value": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "relates", "value": {"kind": "ref", "id": "ADR-CARD-2", "role": "constrained_by"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}, "extra": 1}]}),
    ] {
        let path = write_ops(root, "bad.json", bad);
        let out = run(
            root,
            &[
                "apply",
                "--write",
                "--ops",
                &path.to_string_lossy(),
                "--json",
            ],
        );
        assert_eq!(
            exit_code(&out),
            1,
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_eq!(fs::read(&fr_path).unwrap(), original);
    }

    let write = run(root, &["apply", "--write", "--ops", &set_arg, "--json"]);
    assert_eq!(exit_code(&write), 0);
    let write_json = parse_json(&write);
    assert_eq!(write_json["data"]["dry_run"], false);
    let updated = fs::read_to_string(&fr_path).unwrap();
    let updated_node = parse_str("requirements/FR-07.dall", &updated).unwrap();
    assert_eq!(explicit_nid(&updated_node).unwrap(), original_nid);
    assert_ne!(explicit_hash(&updated_node).unwrap(), original_hash);
    assert_eq!(
        explicit_hash(&updated_node).unwrap(),
        documentall::identity::node_hash(&updated_node)
    );
    assert!(updated.contains("  priority: should\n"));
    assert!(updated.contains("  _nid: "));

    // set prose canonicalizes LF and one-line string rejects newlines.
    let set_prose = write_ops(
        root,
        "prose.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "statement", "value": {"kind": "prose", "text": "Line one.\nLine two."}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &set_prose.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let prose_text = fs::read_to_string(&fr_path).unwrap();
    assert!(prose_text.contains("  statement: ```\nLine one.\nLine two.\n```\n"));

    // add a draft obligation, then add/remove typed refs.
    write_doc(
        root,
        "obligations/OBL-1.dall",
        "use _std::docs::obligation\n\n_std::docs::obligation OBL-1 {\n  title: \"Test obligation\"\n  status: draft\n  statement: ```\nTest obligation.\n```\n}\n",
    );
    let add_ops = write_ops(
        root,
        "add.json",
        json!({"ops": [{"op": "add", "id": "FR-07", "field": "relates", "value": {"kind": "ref", "id": "OBL-1", "role": "satisfies"}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &add_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(fs::read_to_string(&fr_path)
        .unwrap()
        .contains("  relates: @OBL-1 as satisfies\n"));

    let remove_ops = write_ops(
        root,
        "remove.json",
        json!({"ops": [{"op": "remove", "id": "FR-07", "field": "relates", "value": {"kind": "ref", "id": "OBL-1", "role": "satisfies"}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &remove_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!fs::read_to_string(&fr_path).unwrap().contains("@OBL-1"));

    // create child with generated nid/hash and optional after position.
    let create_ops = write_ops(
        root,
        "create.json",
        json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-LOAN-3", "after": "AC-LOAN-1", "fields": {"statement": {"kind": "string", "value": "Additional criterion."}}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &create_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let created_text = fs::read_to_string(&fr_path).unwrap();
    let created = parse_str("requirements/FR-07.dall", &created_text).unwrap();
    let children: Vec<&str> = created.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(children, vec!["AC-LOAN-1", "AC-LOAN-3", "AC-LOAN-2"]);
    let created_child = created.find("AC-LOAN-3").unwrap();
    assert!(is_valid_nid(explicit_nid(created_child).unwrap()));
    assert_eq!(
        explicit_hash(created_child).unwrap(),
        documentall::identity::node_hash(created_child)
    );

    // create generates a fresh random nid each time.
    let backup = created_text.clone();
    let create2 = write_ops(
        root,
        "create2.json",
        json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-LOAN-4", "fields": {"statement": {"kind": "string", "value": "Another."}}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &create2.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 0);
    let after2 = parse_str(
        "requirements/FR-07.dall",
        fs::read_to_string(&fr_path).unwrap().as_str(),
    )
    .unwrap();
    assert_ne!(
        explicit_nid(after2.find("AC-LOAN-3").unwrap()),
        explicit_nid(after2.find("AC-LOAN-4").unwrap())
    );
    let remove_child = write_ops(
        root,
        "remove-child.json",
        json!({"ops": [{"op": "remove", "id": "AC-LOAN-4", "field": "statement"}]}),
    );
    // Remove statement leaves invalid required field -> rejected, no write.
    let before_bad_remove = fs::read(&fr_path).unwrap();
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &remove_child.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), before_bad_remove);
    // Restore after create2 by rewriting original backup before move/rename tests.
    fs::write(&fr_path, &backup).unwrap();

    // move within parent to start and cross-file.
    let move_ops = write_ops(
        root,
        "move.json",
        json!({"ops": [{"op": "move", "id": "AC-LOAN-2", "parent": "FR-07", "position": "start"}]}),
    );
    let moved_nid = {
        let n = parse_str("requirements/FR-07.dall", &backup).unwrap();
        explicit_nid(n.find("AC-LOAN-2").unwrap())
            .unwrap()
            .to_string()
    };
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &move_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let moved_text = fs::read_to_string(&fr_path).unwrap();
    let moved = parse_str("requirements/FR-07.dall", &moved_text).unwrap();
    let children: Vec<&str> = moved.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(children, vec!["AC-LOAN-2", "AC-LOAN-1", "AC-LOAN-3"]);
    assert_eq!(
        explicit_nid(moved.find("AC-LOAN-2").unwrap()).unwrap(),
        moved_nid
    );

    // move activity across files preserves nid, updates file and both files touched.
    let adm = root.join("processes/LENDING.dall");
    let seg = root.join("processes/RETURNS.dall");
    let act_nid = {
        let node = parse_str("processes/LENDING.dall", &fs::read_to_string(&adm).unwrap()).unwrap();
        explicit_nid(node.find("BOOK-LOAN.ACTIVITY-2").unwrap())
            .unwrap()
            .to_string()
    };
    let cross_move = write_ops(
        root,
        "cross-move.json",
        json!({"ops": [{"op": "move", "id": "BOOK-LOAN.ACTIVITY-2", "parent": "BOOK-RETURN", "after": "BOOK-RETURN.ACTIVITY-1"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &cross_move.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let out_json = parse_json(&out);
    let changed: Vec<&str> = out_json["data"]["changed_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(changed.contains(&"processes/LENDING.dall"), "{changed:?}");
    assert!(changed.contains(&"processes/RETURNS.dall"), "{changed:?}");
    let seg_node = parse_str("processes/RETURNS.dall", &fs::read_to_string(&seg).unwrap()).unwrap();
    let child = seg_node.find("BOOK-LOAN.ACTIVITY-2").unwrap();
    assert_eq!(child.file, "processes/RETURNS.dall");
    assert_eq!(explicit_nid(child).unwrap(), act_nid);
    let check = run(root, &["check", "--json"]);
    assert_eq!(
        exit_code(&check),
        0,
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );

    // rename visible ID, preserve nid/hash changes, update typed refs project-wide.
    let fr_nid_before = {
        let n = parse_str(
            "requirements/FR-07.dall",
            &fs::read_to_string(&fr_path).unwrap(),
        )
        .unwrap();
        explicit_nid(&n).unwrap().to_string()
    };
    let fr_hash_before = {
        let n = parse_str(
            "requirements/FR-07.dall",
            &fs::read_to_string(&fr_path).unwrap(),
        )
        .unwrap();
        explicit_hash(&n).unwrap().to_string()
    };
    let rename_ops = write_ops(
        root,
        "rename.json",
        json!({"ops": [{"op": "rename", "id": "FR-07", "new_id": "FR-08"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &rename_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let fr_after = fs::read_to_string(&fr_path).unwrap();
    let fr_node = parse_str("requirements/FR-07.dall", &fr_after).unwrap();
    assert_eq!(fr_node.id, "FR-08");
    assert_eq!(explicit_nid(&fr_node).unwrap(), fr_nid_before);
    assert_ne!(explicit_hash(&fr_node).unwrap(), fr_hash_before);
    let adr_after = fs::read_to_string(&adr_path).unwrap();
    assert!(
        adr_after.contains("  relates: @FR-08 as relates_to\n"),
        "{adr_after}"
    );
    let check = run(root, &["check", "--json"]);
    assert_eq!(
        exit_code(&check),
        0,
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );

    // rename collision rejected without writes.
    let before_collision = fs::read(&fr_path).unwrap();
    let collision = write_ops(
        root,
        "collision.json",
        json!({"ops": [{"op": "rename", "id": "FR-08", "new_id": "ADR-CARD-2"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &collision.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), before_collision);
}

#[test]
fn apply_create_root_creates_missing_file_and_directories_with_imports() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let rel = "nested/new/FR-20.dall";
    let target = root.join(rel);
    let ops = write_ops(
        root,
        "create-root.json",
        json!({"ops": [
            {"op": "create", "file": rel, "type": "_std::docs::fr", "id": "FR-20", "fields": {
                "title": {"kind": "string", "value": "New requirement"},
                "status": {"kind": "bare", "value": "draft"},
                "statement": {"kind": "prose", "text": "A new requirement."}
            }},
            {"op": "create", "parent": "FR-20", "type": "_std::docs::ac", "id": "AC-FR-20-1", "fields": {
                "statement": {"kind": "string", "value": "Criterion."}
            }}
        ]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();

    let dry = run(root, &["apply", "--dry-run", "--ops", &ops_arg, "--json"]);
    assert_eq!(
        exit_code(&dry),
        0,
        "{}",
        String::from_utf8_lossy(&dry.stdout)
    );
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["data"]["changed_files"][0], rel);
    assert!(dry_json["data"]["diff"]
        .as_str()
        .unwrap()
        .contains("+_std::docs::fr FR-20 {"));
    assert!(!target.exists());
    assert!(!root.join("nested").exists());

    let write = run(root, &["apply", "--write", "--ops", &ops_arg, "--json"]);
    assert_eq!(
        exit_code(&write),
        0,
        "{}",
        String::from_utf8_lossy(&write.stdout)
    );
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.starts_with("use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr FR-20 {"),
        "{text}"
    );
    let parsed = documentall::syntax::parse_file_str(rel, &text).unwrap();
    assert_eq!(parsed.imports.len(), 2);
    assert!(is_valid_nid(explicit_nid(&parsed.root).unwrap()));
    assert_eq!(
        explicit_hash(&parsed.root).unwrap(),
        documentall::identity::node_hash(&parsed.root)
    );
    let child = parsed.root.find("AC-FR-20-1").unwrap();
    assert_eq!(child.file, rel);
    assert!(is_valid_nid(explicit_nid(child).unwrap()));

    let check = run(root, &["check", "--json"]);
    assert_eq!(
        exit_code(&check),
        0,
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    let check_json = parse_json(&check);
    assert_eq!(check_json["data"]["errors"], 0);
    let fmt = run(root, &["fmt", "--check", rel]);
    assert_eq!(
        exit_code(&fmt),
        0,
        "{}",
        String::from_utf8_lossy(&fmt.stdout)
    );

    // Root creation is rejected for existing paths, invalid paths, and conflicting fields.
    for bad in [
        json!({"ops": [{"op": "create", "file": rel, "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
        json!({"ops": [{"op": "create", "file": "../escape.dall", "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
        json!({"ops": [{"op": "create", "file": "notes/FR-21.dall.yml", "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
        json!({"ops": [{"op": "create", "file": "ok/FR-21.dall", "parent": "FR-20", "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
        json!({"ops": [{"op": "create", "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
    ] {
        let path = write_ops(root, "create-bad.json", bad);
        let out = run(
            root,
            &[
                "apply",
                "--write",
                "--ops",
                &path.to_string_lossy(),
                "--json",
            ],
        );
        assert_eq!(
            exit_code(&out),
            1,
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(!root.join("ok").exists());
    }
}

#[test]
fn revision_and_expect_revision_guard_apply() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let original = fs::read(&fr_path).unwrap();
    let check = run(root, &["check", "--json"]);
    let check_json = parse_json(&check);
    let revision = check_json["revision"].as_str().unwrap().to_string();
    assert!(revision.starts_with("sha256:"));
    assert_eq!(check_json["data"]["ok"], true);

    let set_ops = json!({
        "ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]
    });
    let matching = write_ops(root, "matching.json", {
        let mut value = set_ops.clone();
        value["expect_revision"] = json!(revision);
        value
    });
    let matching_arg = matching.to_string_lossy().into_owned();
    let dry = run(
        root,
        &["apply", "--dry-run", "--ops", &matching_arg, "--json"],
    );
    assert_eq!(exit_code(&dry), 0);

    let conflict_ops = write_ops(root, "conflict.json", {
        let mut value = set_ops.clone();
        value["expect_revision"] = json!("sha256:deadbeef");
        value
    });
    let conflict_arg = conflict_ops.to_string_lossy().into_owned();
    let conflict = run(
        root,
        &["apply", "--write", "--ops", &conflict_arg, "--json"],
    );
    assert_eq!(exit_code(&conflict), 1);
    assert!(parse_json(&conflict)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-REVISION-CONFLICT"));
    assert_eq!(fs::read(&fr_path).unwrap(), original);

    let plain_ops = write_ops(root, "plain.json", set_ops.clone());
    let plain_arg = plain_ops.to_string_lossy().into_owned();
    let flag_conflict = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &plain_arg,
            "--expect-revision",
            "sha256:deadbeef",
            "--json",
        ],
    );
    assert_eq!(exit_code(&flag_conflict), 1);
    assert!(parse_json(&flag_conflict)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-REVISION-CONFLICT"));
    assert_eq!(fs::read(&fr_path).unwrap(), original);

    let flagged = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &plain_arg,
            "--expect-revision",
            &revision,
            "--json",
        ],
    );
    assert_eq!(exit_code(&flagged), 0);
    assert_ne!(fs::read(&fr_path).unwrap(), original);
    // What a write returns is the revision to expect in the next one.
    let written = parse_json(&flagged)["revision"].clone();
    assert_ne!(written, revision);
    assert_eq!(written, parse_json(&run(root, &["check", "--json"]))["revision"]);
    let next = [
        "apply", "--write", "--ops", &plain_arg, "--expect-revision",
        written.as_str().unwrap(), "--json",
    ];
    assert_eq!(exit_code(&run(root, &next)), 0);
}

/// A project whose notes can hold notes.
fn notes() -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"notes\"\n");
    project.write("types.dall", "_type note {\n  child: note\n}\n");
    write_doc(project.path(), "N.dall", "note N {\n}\n");
    project
}

fn assert_rejected(root: &Path, ops: Value, code: &str) {
    let before = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(before["ok"], true, "{before}");
    let path = write_ops(root, "ops.json", ops);
    for mode in ["--dry-run", "--write"] {
        let output = run(root, &["apply", mode, "--ops", path.to_str().unwrap(), "--json"]);
        assert_eq!(exit_code(&output), 1, "{mode}");
        assert_eq!(parse_json(&output)["diagnostics"][0]["code"], code, "{mode}");
    }
    assert_eq!(parse_json(&run(root, &["check", "--json"]))["revision"], before["revision"]);
}

#[test]
fn apply_move_to_another_file_brings_the_imports() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    write_doc(root, "from.dall", "use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr FR-A {\n  title: \"A\"\n  status: draft\n  statement: \"A\"\n\n  _std::docs::ac AC-A {\n    statement: \"A\"\n  }\n}\n");
    write_doc(root, "to.dall", "use _std::docs::fr\n\n_std::docs::fr FR-B {\n  title: \"B\"\n  status: draft\n  statement: \"B\"\n}\n");
    let ops = write_ops(root, "move.json", json!({"ops": [{"op": "move", "id": "AC-A", "parent": "FR-B"}]}));
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    assert!(project.read("to.dall").contains("use _std::docs::ac\n"));
    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 0, "{}", String::from_utf8_lossy(&check.stdout));
}

#[test]
fn apply_rejects_what_could_not_be_loaded_again() {
    let project = notes();
    let root = project.path();
    let nested = |levels: usize| {
        let ops: Vec<Value> = (1..levels)
            .map(|level| {
                let parent = if level == 1 { "N".to_string() } else { format!("N{}", level - 1) };
                json!({"op": "create", "parent": parent, "type": "note", "id": format!("N{level}")})
            })
            .collect();
        json!({ "ops": ops })
    };
    assert_rejected(root, nested(65), "E-DEPTH");

    let create = |file: &str| json!({"ops": [{"op": "create", "file": file, "type": "note", "id": "M"}]});
    let under = |folders: usize| format!("{}M.dall", "d/".repeat(folders));
    assert_rejected(root, create(&under(65)), "E-APPLY");
    assert_rejected(root, create("N.dall/M.dall"), "E-APPLY");
    #[cfg(unix)]
    {
        let outside = TempDir::empty();
        symlink(outside.path(), root.join("link")).unwrap();
        assert_rejected(root, create("link/M.dall"), "E-APPLY");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    // The limits themselves are valid.
    for ops in [nested(64), create(&under(64))] {
        let path = write_ops(root, "ops.json", ops);
        let output = run(root, &["apply", "--write", "--ops", path.to_str().unwrap(), "--json"]);
        assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    }
    for id in ["N63", "M"] {
        assert_eq!(exit_code(&run(root, &["get", id])), 0, "{id}");
    }
}

#[test]
fn apply_rejects_unknown_ops_invalid_batches_and_old_ops() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let adr_path = root.join("decisions/ADR-CARD-2.dall");
    let fr_original = fs::read(&fr_path).unwrap();
    let adr_original = fs::read(&adr_path).unwrap();

    let unknown_variant_field = write_ops(
        root,
        "unknown-field.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}, "desconocido": true}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &unknown_variant_field.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-APPLY"));
    assert_eq!(fs::read(&fr_path).unwrap(), fr_original);

    let old_ops = write_ops(
        root,
        "old.json",
        json!({"ops": [{"op": "set_field", "id": "FR-07", "field": "priority", "value": "should"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &old_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-APPLY"));

    let unknown_top = root.join("unknown-top.json");
    fs::write(&unknown_top, r#"{"ops":[],"desconocido":1}"#).unwrap();
    let out = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &unknown_top.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-APPLY"));

    let invalid_batch = write_ops(
        root,
        "batch.json",
        json!({"ops": [
            {"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR-CARD-2", "field": "missing_field", "value": {"kind": "string", "text": "x"}}
        ]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &invalid_batch.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), fr_original);
    assert_eq!(fs::read(&adr_path).unwrap(), adr_original);

    // Invalid value kind/shape is rejected.
    let bad_value = write_ops(
        root,
        "bad-value.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "string", "text": "should", "value": "x"}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &bad_value.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
}

#[test]
fn apply_is_atomic_preserves_permissions_and_rewrites_canonically() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let adr_path = root.join("decisions/ADR-CARD-2.dall");
    fs::set_permissions(&fr_path, fs::Permissions::from_mode(0o600)).unwrap();
    let ops = write_ops(
        root,
        "multi.json",
        json!({"ops": [
            {"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR-CARD-2", "field": "title", "value": {"kind": "string", "text": "Changed title"}}
        ]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let mode = fs::metadata(&fr_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "permissions 600 preserved");
    assert_ne!(
        fs::read(&fr_path).unwrap(),
        fs::read(project_dir("demo").join("requirements/FR-07.dall")).unwrap()
    );
    assert!(fs::read_to_string(&adr_path)
        .unwrap()
        .contains("Changed title"));

    // Non-canonical CRLF input is rewritten canonically to LF.
    let crlf_project = TempDir::copy_of("demo");
    let crlf_root = crlf_project.path();
    let fr = crlf_root.join("requirements/FR-07.dall");
    let original = fs::read_to_string(&fr).unwrap();
    let crlf = original.replace('\n', "\r\n");
    fs::write(&fr, crlf.as_bytes()).unwrap();
    let ops = write_ops(
        crlf_root,
        "crlf.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let out = run(
        crlf_root,
        &[
            "apply",
            "--write",
            "--ops",
            &ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let updated = fs::read_to_string(&fr).unwrap();
    assert!(!updated.contains('\r'), "canonical writer emits LF only");
    assert!(updated.contains("  priority: should\n"));
    assert!(updated.ends_with("}\n"));

    // I/O failure restores already replaced files and leaves no temp/backup files.
    let failure_project = TempDir::copy_of("demo");
    let fail_root = failure_project.path();
    let ops = write_ops(
        fail_root,
        "multi.json",
        json!({"ops": [
            {"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR-CARD-2", "field": "title", "value": {"kind": "string", "text": "Must not be written"}}
        ]}),
    );
    let fr = fail_root.join("requirements/FR-07.dall");
    let adr = fail_root.join("decisions/ADR-CARD-2.dall");
    let fr_original = fs::read(&fr).unwrap();
    let adr_original = fs::read(&adr).unwrap();
    fs::set_permissions(
        fail_root.join("decisions"),
        fs::Permissions::from_mode(0o500),
    )
    .unwrap();
    let out = run(
        fail_root,
        &[
            "apply",
            "--write",
            "--ops",
            &ops.to_string_lossy(),
            "--json",
        ],
    );
    fs::set_permissions(
        fail_root.join("decisions"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    assert_eq!(exit_code(&out), 2);
    assert_eq!(fs::read(&fr).unwrap(), fr_original);
    assert_eq!(fs::read(&adr).unwrap(), adr_original);
    for directory in [fail_root.join("requirements"), fail_root.join("decisions")] {
        for entry in fs::read_dir(&directory).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "residual temp file: {name}");
            assert!(!name.contains(".bak."), "residual backup: {name}");
        }
    }
}

#[test]
fn apply_large_file_diff_is_fast() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let mut big = String::from("use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr FR-07 {\n  title: \"Require a library card\"\n  status: approved\n  priority: must\n  verification: test\n  statement: ```\n");
    for i in 0..25_000 {
        big.push_str(&format!("line {i}\n"));
    }
    big.push_str("```\n  derives_from: @BOOK-LOAN\n  relates: @ADR-CARD-2 as constrained_by\n\n  _std::docs::ac AC-LOAN-1 {\n    statement: \"Criterion one.\"\n  }\n\n  _std::docs::ac AC-LOAN-2 {\n    statement: \"Criterion two.\"\n  }\n}\n");
    fs::write(
        &fr_path,
        canonicalize_source("requirements/FR-07.dall", &big),
    )
    .unwrap();
    let ops = write_ops(
        root,
        "big-ops.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let started = Instant::now();
    let out = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &ops.to_string_lossy(),
            "--json",
        ],
    );
    let elapsed = started.elapsed();
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "large file diff took {elapsed:?}"
    );
    let json = parse_json(&out);
    let diff = json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("-  priority: must"));
    assert!(diff.contains("+  priority: should"));
    assert!(diff.len() < 4000, "diff acotado, len={}", diff.len());
}

#[test]
fn a_relative_ops_path_stays_in_the_root_and_an_absolute_one_is_any_file() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let outside_name = format!(
        "documentall-outside-ops-{}-{}.json",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let outside = root.parent().unwrap().join(&outside_name);
    fs::write(
        &outside,
        r#"{"ops":[{"op":"set","id":"FR-07","field":"priority","value":{"kind":"bare","value":"should"}}]}"#,
    )
    .unwrap();
    let absolute = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &outside.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&absolute), 0, "operations are written in a temporary folder");
    let relative = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &format!("../{outside_name}"),
            "--json",
        ],
    );
    assert_eq!(exit_code(&relative), 2);
    assert!(parse_json(&relative)["diagnostics"][0]["message"].as_str().unwrap().contains("< FILE"));
    #[cfg(unix)]
    {
        symlink(&outside, root.join("evil-ops.json")).unwrap();
        let link = run(
            root,
            &["apply", "--dry-run", "--ops", "evil-ops.json", "--json"],
        );
        assert_eq!(exit_code(&link), 2);
    }
    let inside = write_ops(
        root,
        "inside.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let ok = run(
        root,
        &[
            "apply",
            "--dry-run",
            "--ops",
            &inside.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&ok), 0);
    let _ = fs::remove_file(&outside);
}

#[test]
fn get_refs_impact_apply_hash_and_identity_change() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    rewrite_doc(root, "decisions/ADR-CARD-2.dall", |t| {
        t.replace(
            "  relates: @FR-07 as relates_to\n",
            "  relates: @FR-07 as relates_to\n  source: @RFC-9110\n",
        )
    });
    rewrite_doc(root, "diagrams/MEMBER.dall", |t| {
        t.replace(
            "Person who borrows books from the library.",
            "Person who mentions @FR-07.",
        )
    });
    let impact = run(root, &["impact", "FR-07", "--json"]);
    let impact_json = parse_json(&impact);
    let deps = impact_json["data"]["dependents"].as_array().unwrap();
    let adr_dep = deps.iter().find(|d| d["id"] == "ADR-CARD-2").unwrap();
    assert_eq!(adr_dep["via_field"], "relates");
    assert_eq!(adr_dep["via_role"], "relates_to");
    assert_eq!(adr_dep["mention"], false);
    let mention = deps.iter().find(|d| d["id"] == "MEMBER").unwrap();
    assert_eq!(mention["mention"], true);

    let before = parse_json(&run(root, &["get", "FR-07", "--json"]));
    let nid_before = before["data"]["node"]["nid"].as_str().unwrap().to_string();
    let hash_before = before["data"]["node"]["hash"].as_str().unwrap().to_string();
    let ops = write_ops(
        root,
        "hash-ops.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let apply = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&apply), 0);
    let apply_json = parse_json(&apply);
    let applied_dep = apply_json["data"]["impact"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == "ADR-CARD-2")
        .unwrap();
    assert_eq!(applied_dep["via_field"], "relates");
    assert_eq!(applied_dep["via_role"], "relates_to");
    let after = parse_json(&run(root, &["get", "FR-07", "--json"]));
    assert_eq!(
        after["data"]["node"]["nid"], nid_before,
        "_nid is immutable"
    );
    assert_ne!(
        after["data"]["node"]["hash"], hash_before,
        "hash changes with content"
    );
    assert_eq!(
        after["data"]["node"]["hash"],
        after["data"]["node"]["local_hash"]
    );
}

#[test]
fn apply_rejects_reserved_identity_ops_with_specific_codes() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let original = fs::read(&fr_path).unwrap();
    let cases = [
        (
            json!({"ops": [{"op": "set", "id": "FR-07", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "add", "id": "FR-07", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "remove", "id": "FR-07", "field": "_nid"}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "set", "id": "FR-07", "field": "_hash", "value": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_nid": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_hash": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}}]}),
            "E-RESERVED-FIELD",
        ),
    ];
    for (ops, code) in cases {
        let path = write_ops(root, "reserved.json", ops);
        let out = run(
            root,
            &[
                "apply",
                "--write",
                "--ops",
                &path.to_string_lossy(),
                "--json",
            ],
        );
        assert_eq!(
            exit_code(&out),
            1,
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let json = parse_json(&out);
        assert!(
            json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == code),
            "expected {code}: {json}"
        );
        assert_eq!(fs::read(&fr_path).unwrap(), original);
    }
}

#[test]
fn apply_delete_removes_subtree_and_root_file_atomically() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let adr_path = root.join("decisions/ADR-CARD-2.dall");
    let rfc_path = root.join("sources/RFC-9110.dall");
    let fr_original = fs::read(&fr_path).unwrap();
    let adr_original = fs::read(&adr_path).unwrap();

    // Dry-run of a child deletion previews the diff without writing.
    let del_child = write_ops(
        root,
        "del-child.json",
        json!({"ops": [{"op": "delete", "id": "AC-LOAN-2"}]}),
    );
    let del_child_arg = del_child.to_string_lossy().into_owned();
    let dry = run(
        root,
        &["apply", "--dry-run", "--ops", &del_child_arg, "--json"],
    );
    assert_eq!(
        exit_code(&dry),
        0,
        "{}",
        String::from_utf8_lossy(&dry.stdout)
    );
    let dry_json = parse_json(&dry);
    assert_eq!(
        dry_json["data"]["changed_files"][0],
        "requirements/FR-07.dall"
    );
    let diff = dry_json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("-  _std::docs::ac AC-LOAN-2 {"), "{diff}");
    assert!(diff.contains("AC-LOAN-2") && !diff.contains("+  _std::docs::ac"));
    assert_eq!(fs::read(&fr_path).unwrap(), fr_original);

    let write = run(
        root,
        &["apply", "--write", "--ops", &del_child_arg, "--json"],
    );
    assert_eq!(
        exit_code(&write),
        0,
        "{}",
        String::from_utf8_lossy(&write.stdout)
    );
    let after_child = fs::read_to_string(&fr_path).unwrap();
    assert!(!after_child.contains("AC-LOAN-2"));
    assert!(after_child.contains("AC-LOAN-1"));
    assert!(
        after_child.contains("library::fr FR-07") || after_child.contains("_std::docs::fr FR-07")
    );
    assert_eq!(exit_code(&run(root, &["check", "--json"])), 0);

    // Deleting a referenced node is rejected without writing anything.
    let before_ref_delete = fs::read(&fr_path).unwrap();
    let del_ref = write_ops(
        root,
        "del-ref.json",
        json!({"ops": [{"op": "delete", "id": "FR-07"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &del_ref.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    let rejected = parse_json(&out);
    assert!(
        rejected["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-REF-NOT-FOUND"),
        "{rejected}"
    );
    assert_eq!(fs::read(&fr_path).unwrap(), before_ref_delete);
    assert_eq!(fs::read(&adr_path).unwrap(), adr_original);

    // Removing the incoming reference in the same batch allows deleting the
    // root: its children are cascaded and the document file disappears.
    let del_root = write_ops(
        root,
        "del-root.json",
        json!({"ops": [
            {"op": "remove", "id": "ADR-CARD-2", "field": "relates"},
            {"op": "delete", "id": "FR-07"}
        ]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &del_root.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let done = parse_json(&out);
    let changed: Vec<&str> = done["data"]["changed_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        changed,
        vec!["decisions/ADR-CARD-2.dall", "requirements/FR-07.dall"]
    );
    let root_diff = done["data"]["diff"].as_str().unwrap();
    assert!(root_diff.contains("-_std::docs::fr FR-07 {"), "{root_diff}");
    assert!(root_diff.contains("-  _std::docs::ac AC-LOAN-1 {"));
    assert!(!fr_path.exists());
    assert!(!fs::read_to_string(&adr_path)
        .unwrap()
        .contains("relates: @FR-07"));
    assert_eq!(exit_code(&run(root, &["check", "--json"])), 0);

    // An unreferenced root deletion removes just that file and leaves no
    // temporary or backup files behind.
    let del_rfc = write_ops(
        root,
        "del-rfc.json",
        json!({"ops": [{"op": "delete", "id": "RFC-9110"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &del_rfc.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!rfc_path.exists());
    for dir in [
        root.join("sources"),
        root.join("requirements"),
        root.join("decisions"),
    ] {
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "residual temp file: {name}");
            assert!(!name.contains(".bak."), "residual backup: {name}");
        }
    }

    // Missing nodes and unknown fields are rejected.
    for bad in [
        json!({"ops": [{"op": "delete", "id": "MISSING"}]}),
        json!({"ops": [{"op": "delete", "id": "RFC-9110", "extra": true}]}),
    ] {
        let path = write_ops(root, "del-bad.json", bad);
        let out = run(
            root,
            &[
                "apply",
                "--dry-run",
                "--ops",
                &path.to_string_lossy(),
                "--json",
            ],
        );
        assert_eq!(exit_code(&out), 1);
    }
}

#[test]
fn apply_add_first_value_remove_field_and_remove_mismatch() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let add_owner = write_ops(
        root,
        "owner.json",
        json!({"ops": [{"op": "add", "id": "FR-07", "field": "owner", "value": {"kind": "string", "text": "team"}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &add_owner.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(fs::read_to_string(&fr_path)
        .unwrap()
        .contains("  owner: \"team\"\n"));
    // Second add to a non-many field is rejected.
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &add_owner.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    // remove with non-matching value is rejected without writing.
    let before = fs::read(&fr_path).unwrap();
    let mismatch = write_ops(
        root,
        "mismatch.json",
        json!({"ops": [{"op": "remove", "id": "FR-07", "field": "owner", "value": {"kind": "string", "text": "other"}}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &mismatch.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), before);
    // remove without value deletes the whole optional field.
    let remove_field = write_ops(
        root,
        "remove-field.json",
        json!({"ops": [{"op": "remove", "id": "FR-07", "field": "owner"}]}),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &remove_field.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!fs::read_to_string(&fr_path).unwrap().contains("owner:"));
    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 0);
}

#[test]
fn rename_updates_mentions_but_not_code_or_addresses() {
    let dir = TempDir::empty();
    let root = dir.path();
    dir.write("documentall.toml", "name = \"p\"\n");
    dir.write(
        "types.dall",
        "_type note {\n  _field body {\n    kind: prose\n  }\n\n  _field sample {\n    format: code\n    kind: prose\n  }\n}\n",
    );
    write_doc(root, "A.dall", "note A {\n}\n");
    write_doc(
        root,
        "B.dall",
        "note B {\n  body: ```\nSee @A, `@A`, @A-1 and me@A.\n```\n  sample: ```\n@A()\n```\n}\n",
    );
    // Only the ID without a node is reported: not code nor addresses.
    let mut found = parse_json(&run(root, &["check", "--json"]))["diagnostics"].clone();
    found.as_array_mut().unwrap().retain(|item| item["code"] == "W-MENTION-UNRESOLVED");
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert!(found[0]["message"].as_str().unwrap().contains("@A-1"));

    let ops = write_ops(root, "ops.json", json!({"ops": [{"op": "rename", "id": "A", "new_id": "Z"}]}));
    let written = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    assert_eq!(exit_code(&written), 0);
    let text = fs::read_to_string(root.join("B.dall")).unwrap();
    assert!(text.contains("See @Z, `@A`, @A-1 and me@A.") && text.contains("\n@A()\n"), "{text}");
}

#[test]
fn simultaneous_writes_never_leave_an_invalid_project() {
    let project = notes();
    let root = project.path();
    let files: Vec<String> = (0..8).map(|index| format!("M{index}.dall")).collect();
    // Each one is valid alone, but they all create the same ID.
    let batches = files
        .iter()
        .map(|file| json!({"ops": [{"op": "create", "file": file, "type": "note", "id": "M"}]}))
        .collect();
    assert_eq!(apply_at_once(root, batches), 1);
    assert_eq!(files.iter().filter(|file| root.join(file).exists()).count(), 1);
    assert_eq!(exit_code(&run(root, &["check"])), 0);
}

/// Start one `apply --write` per batch, all at once. Returns how many succeeded.
fn apply_at_once(root: &Path, batches: Vec<Value>) -> usize {
    let writers: Vec<_> = batches
        .into_iter()
        .enumerate()
        .map(|(index, ops)| {
            let ops = write_ops(root, &format!("ops-{index}.json"), ops);
            std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
                .current_dir(root)
                .args(["apply", "--write", "--json", "--ops"])
                .arg(ops)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    writers
        .into_iter()
        .filter_map(|mut writer| writer.wait().unwrap().success().then_some(()))
        .count()
}

// Where the folder cannot be locked, a writer may be rejected instead.
#[cfg(unix)]
#[test]
fn simultaneous_writes_queue_instead_of_colliding() {
    let project = notes();
    let root = project.path();
    let batches = (0..8)
        .map(|index| json!({"ops": [{"op": "create", "parent": "N", "type": "note", "id": format!("M{index}")}]}))
        .collect();
    assert_eq!(apply_at_once(root, batches), 8);
    // All of them in the same file, and none lost.
    let text = project.read("N.dall");
    assert!((0..8).all(|index| text.contains(&format!("note M{index} {{"))), "{text}");
    assert_eq!(exit_code(&run(root, &["check"])), 0);
}

fn hashes(root: &Path, id: &str) -> (Value, Value) {
    let state = crate::common::records(&crate::common::export(root));
    let node = crate::common::node(&state, id);
    (node["local_hash"].clone(), node["subtree_hash"].clone())
}

#[test]
fn only_one_of_those_that_read_the_same_node_writes_it() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    let (hash, _) = hashes(root, "FR-07");
    let batches = (0..6)
        .map(|index| {
            let value = json!({"kind": "string", "text": format!("Title {index}")});
            json!({"ops": [{"op": "set", "id": "FR-07", "expect_hash": hash, "field": "title", "value": value}]})
        })
        .collect();
    assert_eq!(apply_at_once(root, batches), 1);
}

#[test]
fn an_expected_hash_guards_only_its_node() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    let title = |id: &str, hash: Option<&Value>| {
        let mut op = json!({"op": "set", "id": id, "field": "title", "value": {"kind": "string", "text": "New"}});
        if let Some(hash) = hash {
            op["expect_hash"] = hash.clone();
        }
        op
    };
    let write = |op: Value| {
        let ops = write_ops(root, "ops.json", json!({"ops": [op]}));
        let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
        assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    };
    let (own, subtree) = hashes(root, "FR-07");

    // A child changes: the texts of the node are still those that were read.
    write(json!({"op": "set", "id": "AC-LOAN-1", "field": "statement", "value": {"kind": "prose", "text": "Other."}}));
    assert_rejected(root, json!({"ops": [title("FR-07", Some(&subtree))]}), "E-HASH-CONFLICT");
    write(title("FR-07", Some(&own)));

    // Now the node itself did. One stale hash stops the whole batch.
    let (other, _) = hashes(root, "AC-LOAN-1");
    let flag = json!({"op": "flag", "id": "AC-LOAN-1", "flag": "suspicious", "expect_hash": other});
    assert_rejected(root, json!({"ops": [flag, title("FR-07", Some(&own))]}), "E-HASH-CONFLICT");
    // Without a hash the last one wins.
    write(title("FR-07", None));

    // Both hashes work, also twice in a batch: they are of what was read.
    let (own, subtree) = hashes(root, "FR-07");
    let mut again = title("FR-07", Some(&subtree));
    again["value"]["text"] = json!("Again");
    let ops = write_ops(root, "ops.json", json!({"ops": [title("FR-07", Some(&own)), again]}));
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap()]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn an_expected_hash_that_cannot_match_is_explained() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    let (own, _) = hashes(root, "FR-07");
    assert_rejected(root, json!({"ops": [{"op": "delete", "id": "GONE", "expect_hash": own}]}), "E-HASH-CONFLICT");
    for bad in ["", "sha256:abc", "n_123"] {
        assert_rejected(root, json!({"ops": [{"op": "flag", "id": "FR-07", "flag": null, "expect_hash": bad}]}), "E-APPLY");
    }
    // Nobody read a node that does not exist yet.
    let create = json!({"op": "create", "file": "M.dall", "type": "note", "id": "M", "expect_hash": own});
    assert_rejected(root, json!({"ops": [create]}), "E-APPLY");
}

#[cfg(unix)]
#[test]
fn a_writer_waits_a_few_seconds_for_its_turn() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    let title = |text: &str| json!({"ops": [{"op": "set", "id": "FR-07", "field": "title", "value": {"kind": "string", "text": text}}]});
    let ops = write_ops(root, "ops.json", title("Mine"));
    let ops = ops.to_str().unwrap();
    let before = project.read("requirements/FR-07.dall");

    let writing = fs::File::open(root).unwrap();
    writing.lock().unwrap();
    // Reading and previewing need no turn.
    assert_eq!(exit_code(&run(root, &["check"])), 0);
    assert_eq!(exit_code(&run(root, &["apply", "--dry-run", "--ops", ops])), 0);
    let start = Instant::now();
    let commands: [&[&str]; 2] = [&["apply", "--write", "--ops", ops, "--json"], &["fmt", "--write", "--json"]];
    std::thread::scope(|scope| {
        for command in commands {
            scope.spawn(move || {
                let output = run(root, command);
                assert_eq!(exit_code(&output), 1);
                assert_eq!(parse_json(&output)["diagnostics"][0]["code"], "E-PROJECT-BUSY");
            });
        }
    });
    assert!(start.elapsed() >= Duration::from_secs(5));
    assert_eq!(project.read("requirements/FR-07.dall"), before);

    // The node is read once the other ends, not before waiting.
    let (hash, _) = hashes(root, "FR-07");
    let mut late = title("Late");
    late["ops"][0]["expect_hash"] = hash;
    let late = write_ops(root, "late.json", late);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| run(root, &["apply", "--write", "--ops", late.to_str().unwrap(), "--json"]));
        std::thread::sleep(Duration::from_millis(500));
        let theirs = title("Theirs").to_string();
        // Still holding the turn, as the other `dall` would.
        write_without_turn(root, &theirs);
        drop(writing);
        let output = waiting.join().unwrap();
        assert_eq!(parse_json(&output)["diagnostics"][0]["code"], "E-HASH-CONFLICT");
    });
    assert!(project.read("requirements/FR-07.dall").contains("title: \"Theirs\""));
}

/// Write a batch as the program that already has the project would.
#[cfg(unix)]
fn write_without_turn(root: &Path, ops: &str) {
    let copy = TempDir::empty();
    let file = "requirements/FR-07.dall";
    let status = std::process::Command::new("cp").arg("-r").arg(root).arg(copy.path().join("p")).status().unwrap();
    assert!(status.success());
    let work = copy.path().join("p");
    let ops = write_ops(&work, "theirs.json", serde_json::from_str(ops).unwrap());
    assert_eq!(exit_code(&run(&work, &["apply", "--write", "--ops", ops.to_str().unwrap()])), 0);
    fs::write(root.join(file), fs::read(work.join(file)).unwrap()).unwrap();
}

/// What a dry run of one operation answers.
fn preview(root: &Path, op: Value) -> Value {
    let ops = write_ops(root, "ops.json", json!({"ops": [op]}));
    parse_json(&run(root, &["apply", "--dry-run", "--ops", ops.to_str().unwrap(), "--json"]))
}

fn ids(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|item| item["id"].as_str().unwrap()).collect()
}

#[test]
fn a_local_type_is_created_at_any_depth_inside_its_owner() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type own {\n  child: mid\n\n  _type loc {\n  }\n}\n\n_type mid {\n  child: \"*\"\n}\n");
    write_doc(root, "O.dall", "own O {\n  mid M {\n    mid N {\n    }\n  }\n}\n");
    write_doc(root, "M.dall", "mid OUT {\n}\n");
    let create = |parent: &str| json!({"op": "create", "parent": parent, "type": "own::loc", "id": "L"});
    assert_rejected(root, json!({"ops": [create("OUT")]}), "E-LOCAL-TYPE-OUTSIDE");
    let ops = write_ops(root, "ops.json", json!({"ops": [create("N")]}));
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    assert_eq!(exit_code(&run(root, &["check"])), 0);
}

#[test]
fn the_impact_includes_what_depends_on_the_parent_left_behind() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  child: note\n\n  _field see {\n    kind: ref\n  }\n}\n");
    write_doc(root, "OLD.dall", "note OLD {\n  note C {\n  }\n}\n");
    write_doc(root, "NEW.dall", "note NEW {\n}\n");
    write_doc(root, "R.dall", "note R {\n  see: @OLD\n}\n");
    for op in [json!({"op": "move", "id": "C", "parent": "NEW"}), json!({"op": "delete", "id": "C"})] {
        let result = preview(root, op.clone());
        assert_eq!(ids(&result["data"]["impact"]), ["R"], "{op}: {result}");
    }
}

#[test]
fn renaming_the_start_document_updates_the_configuration() {
    let project = notes();
    let root = project.path();
    let config = "# Where to begin\nstart = 'N' # the first\nname = \"notes\"\n";
    project.write("documentall.toml", config);
    write_doc(root, "O.dall", "note O {\n}\n");
    let ops = json!({"ops": [
        {"op": "rename", "id": "O", "new_id": "P"},
        {"op": "rename", "id": "N", "new_id": "M"},
        {"op": "rename", "id": "M", "new_id": "HOME"},
    ]});
    let ops = write_ops(root, "ops.json", ops);
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    let result = parse_json(&output);
    assert_eq!(exit_code(&output), 0, "{result}");
    assert_eq!(result["data"]["changed_files"], json!(["N.dall", "O.dall", "documentall.toml"]));
    // Only its value changes.
    assert_eq!(project.read("documentall.toml"), config.replace("'N'", "\"HOME\""));
    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 0);
    assert_eq!(parse_json(&check)["revision"], result["revision"]);
    // Deleting it would leave the project without its start.
    assert_rejected(root, json!({"ops": [{"op": "delete", "id": "HOME"}]}), "E-PROFILE-INVALID");
}

#[test]
fn renaming_leaves_code_alone_and_gives_ids_that_can_be_mentioned() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  _field text {\n    kind: prose\n  }\n}\n");
    write_doc(root, "A.dall", "note A {\n}\n");
    write_doc(root, "B.dall", "note B {\n  text: ```\nSee @A.\n~~~\n@A\n~~~\n```\n}\n");
    for bad in ["X.", "X..", "."] {
        assert_rejected(root, json!({"ops": [{"op": "rename", "id": "A", "new_id": bad}]}), "E-APPLY");
        assert_rejected(root, json!({"ops": [{"op": "create", "file": "X.dall", "type": "note", "id": bad}]}), "E-APPLY");
    }
    let ops = write_ops(root, "ops.json", json!({"ops": [{"op": "rename", "id": "A", "new_id": "X.1"}]}));
    assert_eq!(exit_code(&run(root, &["apply", "--write", "--ops", ops.to_str().unwrap()])), 0);
    assert!(project.read("B.dall").contains("See @X.1.\n~~~\n@A\n~~~\n"));
    // Nor is it valid when written by hand.
    let text = project.read("A.dall").replace("note X.1 {", "note X. {");
    project.write("A.dall", &text);
    let output = parse_json(&run(root, &["check", "--json"]));
    assert!(output["diagnostics"][0]["message"].as_str().unwrap().contains("cannot end with '.'"), "{output}");
}

#[test]
fn a_problem_in_a_new_field_is_located_in_the_text_to_be_written() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  _field when {\n    kind: date\n  }\n}\n");
    write_doc(root, "A.dall", "note A {\n}\n");
    let op = json!({"op": "set", "id": "A", "field": "when", "value": {"kind": "bare", "value": "2026-13-45"}});
    let result = preview(root, op);
    let found = &result["diagnostics"][0];
    assert_eq!((&found["file"], &found["field"]), (&json!("A.dall"), &json!("when")), "{result}");
    assert!(found["line"].as_u64().unwrap() > 1, "{result}");
    let width = found["span"]["end"].as_u64().unwrap() - found["span"]["start"].as_u64().unwrap();
    assert_eq!(width, "2026-13-45".len() as u64, "{result}");
}

/// Two types, `foo` and `bar`, and a document where `foo` is the name of `bar`.
fn swapped_names() -> TempDir {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type foo {\n  child: \"*\"\n}\n\n_type bar {\n  child: \"*\"\n}\n");
    write_doc(root, "F.dall", "foo F {\n  foo G {\n  }\n}\n");
    write_doc(root, "A.dall", "foo A {\n  bar B {\n  }\n}\n");
    let text = project.read("A.dall");
    project.write("A.dall", &format!("use bar as foo\nuse foo as x\n{}", text.replace("foo A", "x  A").replace("bar B", "foo B")));
    assert_eq!(exit_code(&run(root, &["check"])), 0);
    project
}

#[test]
fn writing_a_document_keeps_the_type_of_its_nodes() {
    let project = swapped_names();
    let root = project.path();
    let kind = |id: &str| parse_json(&run(root, &["get", id, "--json"]))["data"]["node"]["kind"].clone();
    let before = (kind("A"), kind("B"));
    assert_eq!(before, (json!("foo"), json!("bar")));
    assert_eq!(exit_code(&run(root, &["fmt", "--write"])), 0);
    assert!(project.read("A.dall").contains("\nx A {"), "{}", project.read("A.dall"));
    assert_eq!(exit_code(&run(root, &["check"])), 0);
    assert_eq!(exit_code(&run(root, &["fmt", "--check"])), 0);
    assert_eq!((kind("A"), kind("B")), before);

    // What arrives from elsewhere gets a name that no other type has.
    project.write("A.dall", &project.read("A.dall").replace("use foo as x\n", "").replace("\nx A {", "\nbar A {"));
    rewrite_doc(root, "A.dall", str::to_string);
    let ops = json!({"ops": [
        {"op": "create", "parent": "A", "type": "foo", "id": "C"},
        {"op": "move", "id": "G", "parent": "A"},
    ]});
    let ops = write_ops(root, "ops.json", ops);
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    assert_eq!((kind("B"), kind("C"), kind("G")), (json!("bar"), json!("foo"), json!("foo")));
    assert_eq!(project.read("A.dall").matches("use foo as ").count(), 1);
}

/// `A` declares `B.dall` as its asset and `[tests.audit]` as its evidence.
fn using_a_document_as_a_file() -> TempDir {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n\n[tests.audit]\nkind = \"file\"\n");
    project.write(
        "types.dall",
        "_type note {\n  _field file {\n    kind: asset\n  }\n\n  _field text {\n    kind: string\n  }\n\n  _check audit {\n    strategy: audit\n    optional: true\n  }\n}\n",
    );
    write_doc(root, "B.dall", "note B {\n}\n");
    project
}

#[test]
fn a_change_is_validated_with_the_files_that_it_leaves() {
    let project = using_a_document_as_a_file();
    let root = project.path();
    std::fs::create_dir(project.path().join("sub")).unwrap();
    write_doc(root, "A.dall", "note A {\n  file: \"sub/../B.dall\"\n}\n");
    assert_eq!(exit_code(&run(root, &["check"])), 0);
    assert_rejected(root, json!({"ops": [{"op": "delete", "id": "B"}]}), "E-ASSET");
    // A file of the same batch is there, wherever it is created.
    let ops = json!({"ops": [
        {"op": "create", "file": "new/deep/C.dall", "type": "note", "id": "C"},
        {"op": "set", "id": "A", "field": "file", "value": {"kind": "string", "text": "new/deep/C.dall"}},
        {"op": "delete", "id": "B"},
    ]});
    let ops = write_ops(root, "ops.json", ops);
    let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
    assert_eq!(exit_code(&run(root, &["check"])), 0);
}

#[test]
fn a_change_of_a_file_given_as_evidence_is_seen_before_writing() {
    let project = using_a_document_as_a_file();
    let root = project.path();
    write_doc(root, "A.dall", "note A {\n  _test: \"B.dall\"\n}\n");
    let hash = parse_json(&run(root, &["get", "A", "--json"]))["data"]["node"]["subtree_hash"].as_str().unwrap().to_string();
    assert_eq!(exit_code(&run(root, &["ack", "A", "--at", &hash])), 0);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
    let op = json!({"op": "set", "id": "B", "field": "text", "value": {"kind": "string", "text": "new"}});
    let result = preview(root, op.clone());
    assert_eq!(ids(&result["data"]["stale_acks"]), ["A"], "{result}");
    let ops = write_ops(root, "ops.json", json!({"ops": [op]}));
    let args = ["apply", "--write", "--strict", "--ops", ops.to_str().unwrap(), "--json"];
    let output = run(root, &args);
    assert_eq!(exit_code(&output), 1);
    assert_eq!(parse_json(&output)["diagnostics"][0]["code"], "W-REF-STALE");
    assert!(!project.read("B.dall").contains("new"));
    // Its format says nothing that has to be read again.
    project.write("B.dall", &format!("\n{}", project.read("B.dall")));
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
    assert_eq!(exit_code(&run(root, &["fmt", "--write", "--strict"])), 0);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
}

#[test]
fn an_ack_does_not_change_what_it_acknowledges() {
    let project = using_a_document_as_a_file();
    let root = project.path();
    // One is its own evidence, and the other is the evidence of a third one.
    write_doc(root, "A.dall", "note A {\n  _test: \"A.dall\"\n}\n");
    write_doc(root, "C.dall", "note C {\n  _test: \"A.dall\"\n}\n");
    let hash = |id: &str| parse_json(&run(root, &["get", id, "--json"]))["data"]["node"]["subtree_hash"].as_str().unwrap().to_string();
    let output = run(root, &["ack", &format!("A={}", hash("A")), &format!("C={}", hash("C"))]);
    assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
    // What it says still counts.
    let op = json!({"op": "set", "id": "A", "field": "text", "value": {"kind": "string", "text": "new"}});
    assert_eq!(ids(&preview(root, op)["data"]["stale_acks"]), ["A", "C"]);
}

#[test]
fn evidence_is_found_in_a_folder_that_the_same_batch_creates() {
    let project = using_a_document_as_a_file();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n\n[tests.audit]\nkind = \"file\"\nroot = \"proof\"\n");
    let ops = json!({"ops": [
        {"op": "create", "file": "proof/D.dall", "type": "note", "id": "D"},
        {"op": "create", "file": "A.dall", "type": "note", "id": "A", "fields": {"_test": {"kind": "string", "text": "D.dall"}}},
    ]});
    let ops = write_ops(root, "ops.json", ops);
    let found = |mode: &str| {
        let output = run(root, &["apply", mode, "--ops", ops.to_str().unwrap(), "--json"]);
        assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(!found("--dry-run").contains("W-TEST-NOT-FOUND"));
    assert!(!found("--write").contains("W-TEST-NOT-FOUND"));
}

#[test]
fn apply_says_only_what_the_change_brings() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  child: note\n\n  _field body {\n    kind: prose\n  }\n\n  _field see {\n    kind: ref\n  }\n}\n");
    write_doc(root, "A.dall", "note A {\n  body: \"Thanks @someone.\"\n\n  note A1 {\n  }\n}\n");
    write_doc(root, "B.dall", "note B {\n  see: @A\n}\n");
    write_doc(root, "C.dall", "note C {\n  see: @B\n}\n");
    write_doc(root, "D.dall", "note D {\n}\n");
    let body = |text: &str| json!({"op": "set", "id": "D", "field": "body", "value": {"kind": "prose", "text": text}});

    let result = preview(root, body("See @nobody and @A."));
    let found = result["diagnostics"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{result}");
    assert_eq!((&found[0]["code"], &found[0]["node"]), (&json!("W-MENTION-UNRESOLVED"), &json!("D")));
    assert_eq!(result["omitted_diagnostics"], json!({"W-ACK-MISSING": 3, "W-MENTION-UNRESOLVED": 1}));
    assert_eq!(ids(&result["data"]["ack_needed"]), ["D"], "the others already lacked it");
    assert!(result["data"].get("diagnostics").is_none(), "they are in the envelope");

    // A new name does not make an old warning new.
    let renamed = preview(root, json!({"op": "rename", "id": "A", "new_id": "Z"}));
    assert!(renamed["diagnostics"].as_array().unwrap().is_empty(), "{renamed}");
    // Only what is one step away is listed.
    let changed = preview(root, json!({"op": "delete", "id": "A1"}));
    assert_eq!((ids(&changed["data"]["impact"]), &changed["data"]["impact_total"]), (vec!["B"], &json!(2)));

    let ops = write_ops(root, "ops.json", json!({"ops": [body("See @nobody.")]}));
    let text = run(root, &["apply", "--dry-run", "--ops", ops.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("not shown, already there: 3 W-ACK-MISSING, 1 W-MENTION-UNRESOLVED"), "{text}");
}

#[test]
fn a_root_moves_under_another_node_and_back_to_a_file() {
    let project = notes();
    let root = project.path();
    write_doc(root, "O.dall", "note O {\n  note P {\n  }\n}\n");
    let nid = |id: &str| parse_json(&run(root, &["get", id, "--json"]))["data"]["node"]["nid"].clone();
    let file = |id: &str| parse_json(&run(root, &["get", id, "--json"]))["data"]["node"]["file"].clone();
    let write = |ops: Value| {
        let ops = write_ops(root, "ops.json", json!({ "ops": ops }));
        let output = run(root, &["apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
        assert_eq!(exit_code(&output), 0, "{}", String::from_utf8_lossy(&output.stdout));
        assert_eq!(exit_code(&run(root, &["check"])), 0);
    };
    let known = [nid("O"), nid("P")];

    write(json!([{"op": "move", "id": "O", "parent": "N"}]));
    assert!(!root.join("O.dall").exists(), "it had nothing else");
    assert_eq!(file("P"), "N.dall");
    write(json!([{"op": "move", "id": "P", "file": "deep/P"}]));
    assert_eq!(file("P"), "deep/P.dall");
    // A document changes its file in the same way.
    write(json!([{"op": "move", "id": "P", "file": "P"}]));
    assert!(!root.join("deep/P.dall").exists());
    assert_eq!([nid("O"), nid("P")], known, "they are the same nodes");

    for op in [
        json!({"op": "move", "id": "P"}),
        json!({"op": "move", "id": "P", "parent": "N", "file": "Q"}),
        json!({"op": "move", "id": "P", "file": "Q", "after": "O"}),
        json!({"op": "move", "id": "P", "file": "N"}),
        json!({"op": "move", "id": "N", "parent": "O"}),
    ] {
        assert_rejected(root, json!({ "ops": [op] }), "E-APPLY");
    }
}
