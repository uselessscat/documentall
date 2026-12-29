//! Anti-rot contract tests: derived subtree hashes (`h2_`), inline `_ack`,
//! the `review ack` command, `--strict` promotion and the `apply` acknowledgement
//! preview.

use crate::common::{dall as run, exit_code, parse_json, TempDir};
use crate::support::write_doc;
use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::{json, Value};

use documentall::format::serialize_file;
use documentall::identity::{
    explicit_ack, explicit_hash, explicit_nid, materialize_hash, set_ack, set_nid, subtree_hashes_v1,
    Surroundings,
};
use documentall::model::Node;
use documentall::operations::ack_index::AckIndex;
use documentall::syntax::parse_file_str;
use documentall::validate::load_project;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

fn codes(json: &Value) -> Vec<String> {
    json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap_or("").to_string())
        .collect()
}

fn diagnostic<'a>(json: &'a Value, code: &str) -> Option<&'a Value> {
    json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == code)
}

fn find_mut<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in node.children.iter_mut() {
        if let Some(found) = find_mut(child, id) {
            return Some(found);
        }
    }
    None
}

fn edit_doc(root: &Path, rel: &str, transform: impl FnOnce(&mut Node)) {
    let path = root.join(rel);
    let text = fs::read_to_string(&path).unwrap();
    let mut parsed = parse_file_str(rel, &text).unwrap();
    transform(&mut parsed.root);
    fs::write(&path, serialize_file(&parsed).unwrap()).unwrap();
}

fn remove_ack(root: &Path, rel: &str, id: &str) {
    edit_doc(root, rel, |node| {
        let node = find_mut(node, id).unwrap_or_else(|| panic!("node {id} not found in {rel}"));
        node.fields.retain(|field| field.key != "_ack");
    });
}

fn overwrite_ack(root: &Path, rel: &str, id: &str, value: &str) {
    edit_doc(root, rel, |node| {
        let node = find_mut(node, id).unwrap_or_else(|| panic!("node {id} not found in {rel}"));
        set_ack(node, value);
    });
}

fn write_ops(root: &Path, name: &str, ops: Value) -> String {
    let path = root.join(name);
    fs::write(&path, serde_json::to_string(&ops).unwrap()).unwrap();
    path.to_string_lossy().into_owned()
}

fn ack_index(root: &Path) -> AckIndex {
    let project = load_project(root).expect("project loads");
    AckIndex::build(&project)
}

fn subtree_hash(root: &Path, id: &str) -> String {
    ack_index(root)
        .entry(id)
        .unwrap_or_else(|| panic!("node {id} not found"))
        .subtree_hash
        .clone()
}

fn run_ack_batch(root: &Path, pairs: &[String], extra: &[&str]) -> Output {
    let mut args: Vec<&str> = vec!["review", "ack", "--write"];
    for pair in pairs {
        args.push(pair.as_str());
    }
    args.extend_from_slice(extra);
    args.push("--json");
    run(root, &args)
}

fn stamp(node: &mut Node, counter: &mut usize) {
    *counter += 1;
    set_nid(node, &format!("n_{:032x}", *counter));
    for child in &mut node.children {
        stamp(child, counter);
    }
    materialize_hash(node);
}

fn canonical_source(rel: &str, source: &str) -> String {
    let mut parsed = parse_file_str(rel, source).expect("fixture source parses");
    let mut counter = 0usize;
    stamp(&mut parsed.root, &mut counter);
    serialize_file(&parsed).expect("fixture serializes")
}

#[test]
fn check_reports_ack_states_and_strict_promotes_warnings_to_errors() {
    let project = TempDir::copy_of("demo");
    let root = project.path();

    // The shipped example is fully acknowledged: no warnings, strict is clean.
    let clean = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(exit_code(&run(root, &["check", "--json"])), 0);
    assert_eq!(clean["ok"], true);
    assert!(
        clean["diagnostics"].as_array().unwrap().is_empty(),
        "{clean}"
    );
    assert_eq!(clean["data"]["pending_acks"], 0);
    let strict_clean = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&strict_clean), 0, "strict on a clean project");

    // A node with children/incoming references and no `_ack` is W-ACK-MISSING.
    remove_ack(root, "requirements/FR-07.dall", "FR-07");
    let missing = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&missing), 0, "warnings do not fail by default");
    let missing_json = parse_json(&missing);
    assert_eq!(missing_json["ok"], true);
    assert_eq!(missing_json["data"]["warnings"], 1);
    assert_eq!(missing_json["data"]["pending_acks"], 1);
    let found = diagnostic(&missing_json, "W-ACK-MISSING").expect("W-ACK-MISSING");
    assert_eq!(found["severity"], "warning");
    assert_eq!(found["node"], "FR-07");
    let current = subtree_hash(root, "FR-07");
    let message = found["message"].as_str().unwrap();
    assert!(message.contains(&current), "{message}");
    assert!(message.contains("dall context FR-07"), "{message}");
    assert!(
        message.contains("dall review explain FR-07") && !message.contains("--write"),
        "{message}"
    );

    let missing_strict = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&missing_strict), 1, "strict promotes the warning");
    let strict_json = parse_json(&missing_strict);
    assert_eq!(strict_json["ok"], false);
    let promoted = diagnostic(&strict_json, "W-ACK-MISSING").expect("W-ACK-MISSING");
    assert_eq!(promoted["severity"], "error", "code stays stable");
    assert_eq!(strict_json["data"]["errors"], 1);

    // An outdated `_ack` is W-REF-STALE and lists the affected incoming refs.
    overwrite_ack(
        root,
        "requirements/FR-07.dall",
        "FR-07",
        "h2_00000000000000000000000000000000",
    );
    let stale = parse_json(&run(root, &["check", "--json"]));
    assert!(
        !codes(&stale).contains(&"W-ACK-MISSING".to_string()),
        "{stale}"
    );
    let found = diagnostic(&stale, "W-REF-STALE").expect("W-REF-STALE");
    assert_eq!(found["severity"], "warning");
    let message = found["message"].as_str().unwrap();
    assert!(
        message.contains("h2_00000000000000000000000000000000"),
        "{message}"
    );
    assert!(message.contains(&current), "{message}");
    assert!(message.contains("ADR-CARD-2.relates"), "{message}");
    assert!(message.contains("dall context FR-07"), "{message}");
    let stale_strict = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&stale_strict), 1);
    assert_eq!(
        diagnostic(&parse_json(&stale_strict), "W-REF-STALE").unwrap()["severity"],
        "error"
    );

    // A leaf without incoming references needs no `_ack` at all.
    assert!(explicit_ack(&{
        let text = fs::read_to_string(root.join("requirements/FR-07.dall")).unwrap();
        let parsed = parse_file_str("requirements/FR-07.dall", &text).unwrap();
        parsed.root.children[0].clone()
    })
    .is_none());

    // Acknowledging again makes both plain and strict checks clean.
    let out = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let clean_again = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&clean_again), 0);
    assert!(parse_json(&clean_again)["diagnostics"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn ack_writes_only_the_ack_field_is_idempotent_and_changes_the_revision() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let acked_original = fs::read_to_string(&fr_path).unwrap();

    remove_ack(root, "requirements/FR-07.dall", "FR-07");
    let missing_text = fs::read_to_string(&fr_path).unwrap();
    assert_ne!(missing_text, acked_original);
    let revision_missing = parse_json(&run(root, &["check", "--json"]))["revision"]
        .as_str()
        .unwrap()
        .to_string();

    let get = parse_json(&run(root, &["get", "FR-07", "--json"]));
    let node = &get["data"]["node"];
    let current = node["subtree_hash"].as_str().unwrap().to_string();
    assert!(current.starts_with("h2_"));
    assert_eq!(node["ack"], Value::Null);
    assert_eq!(node["ack_status"], "missing");
    assert_eq!(node["needs_ack"], true);
    let nid = node["nid"].as_str().unwrap().to_string();

    // A wrong or malformed hash is rejected without writing anything.
    for bad in [
        "h2_00000000000000000000000000000000",
        "not-a-hash",
        "h1_174e68616ffa33026a1e26836146084c",
    ] {
        let out = run(root, &["review", "ack", "--write", "FR-07", "--at", bad, "--json"]);
        assert_eq!(exit_code(&out), 1, "at={bad}");
        let json = parse_json(&out);
        assert_eq!(json["ok"], false);
        assert!(
            codes(&json).contains(&"E-ACK-HASH-MISMATCH".to_string()),
            "{json}"
        );
        assert_eq!(fs::read_to_string(&fr_path).unwrap(), missing_text);
    }

    // Without `--write` it previews the canonical rewrite and writes nothing.
    let dry = run(
        root,
        &["review", "ack", "FR-07", "--at", &current, "--json"],
    );
    assert_eq!(exit_code(&dry), 0);
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["data"]["dry_run"], true);
    assert_eq!(
        dry_json["data"]["changed_files"],
        json!(["requirements/FR-07.dall"])
    );
    assert!(dry_json["data"]["diff"]
        .as_str()
        .unwrap()
        .contains(&format!("+  _ack: {current}")));
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), missing_text);
    let dry_again = run(
        root,
        &["review", "ack", "FR-07", "--at", &current, "--json"],
    );
    assert_eq!(dry.stdout, dry_again.stdout, "dry-run is deterministic");

    // Writing only touches the reserved `_ack` line.
    let out = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json = parse_json(&out);
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["dry_run"], false);
    assert_eq!(json["data"]["acked"][0]["id"], "FR-07");
    assert_eq!(json["data"]["acked"][0]["nid"], nid);
    assert_eq!(json["data"]["acked"][0]["subtree_hash"], current);
    assert_eq!(
        json["data"]["changed_files"],
        json!(["requirements/FR-07.dall"])
    );
    let written = fs::read_to_string(&fr_path).unwrap();
    assert_eq!(
        written, acked_original,
        "acknowledging restores exactly the canonical bytes"
    );
    let parsed = parse_file_str("requirements/FR-07.dall", &written).unwrap();
    let fr = &parsed.root;
    assert_eq!(explicit_ack(fr), Some(current.as_str()));
    assert!(explicit_nid(fr).is_some());
    assert_eq!(
        explicit_hash(fr).unwrap(),
        documentall::identity::node_hash(fr)
    );
    assert!(written.contains("  relates: @ADR-CARD-2 as constrained_by\n"));
    let position = |needle: &str| written.find(needle).unwrap();
    assert!(position("_hash:") < position("_ack:"));
    assert!(position("_ack:") < position("_nid:"));
    assert!(position("_nid:") < position("derives_from:"));

    // Idempotent: acknowledging an up-to-date node changes nothing.
    let again = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    assert_eq!(exit_code(&again), 0);
    let again_json = parse_json(&again);
    assert_eq!(again_json["data"]["changed_files"], json!([]));
    assert_eq!(again_json["data"]["diff"], "");
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), written);

    // The project revision covers the new bytes.
    let revision_after = parse_json(&run(root, &["check", "--json"]))["revision"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(revision_missing, revision_after);
    let check = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(check["data"]["pending_acks"], 0);
    assert!(
        check["diagnostics"].as_array().unwrap().is_empty(),
        "{check}"
    );
}

#[test]
fn ack_batch_writes_one_file_once_and_rejects_bad_batches() {
    let project = TempDir::copy_of("demo");
    let root = project.path();

    remove_ack(root, "processes/LENDING.dall", "BOOK-LOAN");
    remove_ack(root, "processes/LENDING.dall", "BOOK-LOAN.ACTIVITY-1");
    remove_ack(root, "requirements/FR-07.dall", "FR-07");
    let lending_before = fs::read_to_string(root.join("processes/LENDING.dall")).unwrap();
    let fr_before = fs::read_to_string(root.join("requirements/FR-07.dall")).unwrap();
    let pairs = vec![
        format!("BOOK-LOAN={}", subtree_hash(root, "BOOK-LOAN")),
        format!(
            "BOOK-LOAN.ACTIVITY-1={}",
            subtree_hash(root, "BOOK-LOAN.ACTIVITY-1")
        ),
        format!("FR-07={}", subtree_hash(root, "FR-07")),
    ];

    // One wrong hash in a batch aborts the whole batch without writing.
    let mut bad_batch = pairs.clone();
    bad_batch[1] = "BOOK-LOAN.ACTIVITY-1=h2_00000000000000000000000000000000".to_string();
    let out = run_ack_batch(root, &bad_batch, &[]);
    assert_eq!(exit_code(&out), 1);
    assert!(codes(&parse_json(&out)).contains(&"E-ACK-HASH-MISMATCH".to_string()));
    assert_eq!(
        fs::read_to_string(root.join("processes/LENDING.dall")).unwrap(),
        lending_before
    );
    assert_eq!(
        fs::read_to_string(root.join("requirements/FR-07.dall")).unwrap(),
        fr_before
    );

    // Usage errors: no targets, no proof of reading, mixed forms, duplicates.
    let mixed_at = run(
        root,
        &[
            "review",
            "ack",
            "--write",
            "FR-07",
            "--at",
            "h2_00000000000000000000000000000000",
            pairs[0].as_str(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&mixed_at), 2);
    assert!(codes(&parse_json(&mixed_at)).contains(&"E-USAGE".to_string()));
    let duplicated = run_ack_batch(root, &[pairs[2].clone(), pairs[2].clone()], &[]);
    assert_eq!(exit_code(&duplicated), 2);
    assert!(codes(&parse_json(&duplicated)).contains(&"E-USAGE".to_string()));
    for args in [vec!["review", "ack", "--write", "--json"], vec!["review", "ack", "--write", "FR-07", "--json"]] {
        let out = run(root, &args);
        assert_eq!(exit_code(&out), 2, "args={args:?}");
        let json = parse_json(&out);
        assert!(codes(&json).contains(&"E-USAGE".to_string()), "{json}");
    }

    // The batch writes every target; two of them share one file.
    let out = run_ack_batch(root, &pairs, &[]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json = parse_json(&out);
    let acked: Vec<&str> = json["data"]["acked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(acked, vec!["BOOK-LOAN", "BOOK-LOAN.ACTIVITY-1", "FR-07"]);
    assert_eq!(
        json["data"]["changed_files"],
        json!(["processes/LENDING.dall", "requirements/FR-07.dall"])
    );
    let lending = fs::read_to_string(root.join("processes/LENDING.dall")).unwrap();
    assert_eq!(
        lending.matches("_ack:").count(),
        lending_before.matches("_ack:").count() + 2,
        "{lending}"
    );
    assert!(lending.contains(&format!(
        "  _ack: {}\n",
        pairs[0].split('=').nth(1).unwrap()
    )));
    assert_eq!(
        parse_json(&run(root, &["check", "--strict", "--json"]))["data"]["pending_acks"],
        0
    );
}

#[test]
fn ack_limit_comes_from_the_toml_and_is_overridden_by_the_cli() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    fs::write(
        root.join("documentall.toml"),
        "name = \"documentall-demo\"\nack_limit = 1\n",
    )
    .unwrap();
    remove_ack(root, "requirements/FR-07.dall", "FR-07");
    remove_ack(root, "processes/RETURNS.dall", "BOOK-RETURN");
    let fr = subtree_hash(root, "FR-07");
    let returns = subtree_hash(root, "BOOK-RETURN");
    let before_fr = fs::read_to_string(root.join("requirements/FR-07.dall")).unwrap();
    let before_returns = fs::read_to_string(root.join("processes/RETURNS.dall")).unwrap();

    let batch = vec![format!("FR-07={fr}"), format!("BOOK-RETURN={returns}")];
    let out = run_ack_batch(root, &batch, &[]);
    assert_eq!(exit_code(&out), 1);
    let json = parse_json(&out);
    assert!(codes(&json).contains(&"E-ACK-LIMIT".to_string()), "{json}");
    assert_eq!(
        fs::read_to_string(root.join("requirements/FR-07.dall")).unwrap(),
        before_fr
    );
    assert_eq!(
        fs::read_to_string(root.join("processes/RETURNS.dall")).unwrap(),
        before_returns
    );

    // `--limit` overrides the project limit for this invocation only.
    let out = run_ack_batch(root, &batch, &["--limit", "2"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(parse_json(&out)["data"]["limit"], 2);

    // A non-positive limit is a usage error.
    let out = run_ack_batch(root, &batch, &["--limit", "0"]);
    assert_eq!(exit_code(&out), 2);
    assert!(codes(&parse_json(&out)).contains(&"E-USAGE".to_string()));

    // The effective limit is exposed by `schema get --json`.
    let schema = parse_json(&run(root, &["schema", "get", "--json"]));
    assert_eq!(schema["data"]["ack_limit"], 1);
    assert_eq!(schema["data"]["ack_limit_default"], 30);
}

#[test]
fn ack_default_limit_of_thirty_is_enforced() {
    let project = TempDir::empty();
    let root = project.path();
    fs::write(root.join("documentall.toml"), "name = \"acks\"\n").unwrap();
    let mut source = String::from(
        "use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr ROOT {\n  title: \"Root\"\n  status: draft\n  statement: \"Root statement.\"\n",
    );
    for index in 1..=31 {
        source.push_str(&format!(
            "\n  _std::docs::ac AC-{index} {{\n    statement: \"Criterion {index}.\"\n  }}\n"
        ));
    }
    source.push_str("}\n");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(
        root.join("docs/many.dall"),
        canonical_source("docs/many.dall", &source),
    )
    .unwrap();

    let index = ack_index(root);
    let mut pairs: Vec<String> = (1..=31)
        .map(|number| {
            let id = format!("AC-{number}");
            let entry = index.entry(&id).unwrap_or_else(|| panic!("missing {id}"));
            assert!(!entry.needs_ack, "leaf criteria need no acknowledgement");
            format!("{id}={}", entry.subtree_hash)
        })
        .collect();
    let batch = pairs.clone();
    let out = run_ack_batch(root, &batch, &[]);
    assert_eq!(exit_code(&out), 1, "31 acks exceed the default limit of 30");
    assert!(codes(&parse_json(&out)).contains(&"E-ACK-LIMIT".to_string()));
    assert!(!fs::read_to_string(root.join("docs/many.dall"))
        .unwrap()
        .contains("_ack:"));

    // 30 fits, and `--limit` raises the ceiling for this invocation.
    pairs.truncate(30);
    let out = run_ack_batch(root, &pairs, &[]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let out = run_ack_batch(root, &batch, &["--limit", "31"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(
        fs::read_to_string(root.join("docs/many.dall"))
            .unwrap()
            .matches("_ack:")
            .count(),
        31
    );
}

#[test]
fn ack_rejects_unknown_and_profile_nodes_and_validates_before_writing() {
    let project = TempDir::copy_of("demo");
    let root = project.path();

    let missing = run(
        root,
        &[
            "review", "ack", "--write",
            "NO-EXISTE",
            "--at",
            "h2_00000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(exit_code(&missing), 1);
    assert!(codes(&parse_json(&missing)).contains(&"E-NOT-FOUND".to_string()));

    // `demo::fr` is a profile `_type` node: it never carries `_ack`.
    let profile = run(
        root,
        &[
            "review", "ack", "--write",
            "demo::fr",
            "--at",
            "h2_00000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(exit_code(&profile), 1);
    assert!(codes(&parse_json(&profile)).contains(&"E-ACK-PROFILE".to_string()));

    // A structurally invalid project is never acknowledged.
    overwrite_ack(
        root,
        "decisions/ADR-CARD-2.dall",
        "ADR-CARD-2",
        "h2_00000000000000000000000000000000",
    );
    edit_doc(root, "decisions/ADR-CARD-2.dall", |node| {
        node.fields.retain(|field| field.key != "title");
    });
    let invalid_bytes = fs::read(root.join("decisions/ADR-CARD-2.dall")).unwrap();
    let broken = run(
        root,
        &[
            "review", "ack", "--write",
            "ADR-CARD-2",
            "--at",
            "h2_00000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(exit_code(&broken), 1);
    let json = parse_json(&broken);
    assert!(
        codes(&json).contains(&"E-FIELD-MISSING".to_string()),
        "{json}"
    );
    assert_eq!(
        fs::read(root.join("decisions/ADR-CARD-2.dall")).unwrap(),
        invalid_bytes,
        "an invalid project is never acknowledged"
    );
}

#[cfg(unix)]
#[test]
fn ack_is_atomic_and_leaves_no_residue_when_the_write_fails() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    remove_ack(root, "requirements/FR-07.dall", "FR-07");
    let current = subtree_hash(root, "FR-07");
    let fr_path = root.join("requirements/FR-07.dall");
    let before = fs::read(&fr_path).unwrap();

    let directory = root.join("requirements");
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
    let out = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(exit_code(&out), 2, "I/O failure is exit 2");
    assert!(codes(&parse_json(&out)).contains(&"E-IO".to_string()));
    assert_eq!(fs::read(&fr_path).unwrap(), before, "nothing was written");
    for entry in fs::read_dir(&directory).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".tmp."), "residual temp file: {name}");
        assert!(!name.contains(".bak."), "residual backup: {name}");
    }

    // With permissions restored the same acknowledgement succeeds.
    let ok = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    assert_eq!(exit_code(&ok), 0);
    assert_ne!(fs::read(&fr_path).unwrap(), before);
}

#[test]
fn apply_previews_pending_acks_never_rewrites_ack_and_strict_blocks() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let original = fs::read_to_string(&fr_path).unwrap();
    let old_ack = explicit_ack(
        &parse_file_str("requirements/FR-07.dall", &original)
            .unwrap()
            .root,
    )
    .unwrap()
    .to_string();

    let ops = write_ops(
        root,
        "set.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );

    // Dry-run reports the node that will need a new acknowledgement.
    let dry = run(root, &["apply", "--ops", &ops, "--json"]);
    assert_eq!(exit_code(&dry), 0);
    let dry_json = parse_json(&dry);
    let stale = dry_json["data"]["stale_acks"].as_array().unwrap();
    // The one that refers to it has to be reviewed too, and is told why.
    assert_eq!(stale.len(), 2, "{dry_json}");
    assert_eq!(stale[0]["id"], "ADR-CARD-2");
    assert_eq!(stale[0]["changed"], json!(["FR-07"]));
    let stale = &stale[1..];
    assert_eq!(stale[0]["id"], "FR-07");
    assert_eq!(stale[0]["ack"], old_ack);
    assert!(stale[0]["subtree_hash"]
        .as_str()
        .unwrap()
        .starts_with("h2_"));
    assert_ne!(stale[0]["subtree_hash"], stale[0]["ack"]);
    assert_eq!(stale[0]["incoming"][0]["from"], "ADR-CARD-2");
    assert_eq!(stale[0]["incoming"][0]["field"], "relates");
    assert!(dry_json["data"]["ack_needed"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), original);

    // `--strict` refuses to write while acknowledgements are pending.
    let strict = run(
        root,
        &["apply", "--write", "--strict", "--ops", &ops, "--json"],
    );
    assert_eq!(exit_code(&strict), 1);
    let strict_json = parse_json(&strict);
    let promoted = diagnostic(&strict_json, "W-REF-STALE").expect("W-REF-STALE");
    assert_eq!(promoted["severity"], "error");
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), original);

    // Without `--strict` the write proceeds and `_ack` is left untouched.
    let write = run(root, &["apply", "--write", "--ops", &ops, "--json"]);
    assert_eq!(
        exit_code(&write),
        0,
        "{}",
        String::from_utf8_lossy(&write.stdout)
    );
    let written = fs::read_to_string(&fr_path).unwrap();
    assert!(written.contains(&format!("  _ack: {old_ack}\n")));
    assert!(written.contains("  priority: should\n"));
    let pending = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(pending["data"]["pending_acks"], 2);
    let referrer = diagnostic(&pending, "W-REF-STALE").unwrap();
    assert_eq!(referrer["node"], "ADR-CARD-2");
    assert!(referrer["message"].as_str().unwrap().contains("it points to @FR-07, also pending"));

    // Acknowledging the new subtree hash clears the project again.
    let current = subtree_hash(root, "FR-07");
    assert_ne!(current, old_ack);
    let ack = run(root, &["review", "ack", "--write", "FR-07", "--at", &current, "--json"]);
    assert_eq!(exit_code(&ack), 0);
    let referrer = subtree_hash(root, "ADR-CARD-2");
    assert_eq!(exit_code(&run(root, &["review", "ack", "--write", "ADR-CARD-2", "--at", &referrer])), 0);
    let check = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&check), 0);
}

#[test]
fn apply_rejects_ack_as_an_op_field_and_create_leaves_new_nodes_unacknowledged() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let original = fs::read(&fr_path).unwrap();

    for (ops, code) in [
        (
            json!({"ops": [{"op": "set", "id": "FR-07", "field": "_ack", "value": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "add", "id": "FR-07", "field": "_ack", "value": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "remove", "id": "FR-07", "field": "_ack"}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_ack": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}}]}),
            "E-RESERVED-FIELD",
        ),
    ] {
        let path = write_ops(root, "reserved.json", ops);
        let out = run(root, &["apply", "--write", "--ops", &path, "--json"]);
        assert_eq!(exit_code(&out), 1);
        assert!(codes(&parse_json(&out)).contains(&code.to_string()));
        assert_eq!(fs::read(&fr_path).unwrap(), original);
    }

    // `create` materializes `_nid` and `_hash` but never `_ack`.
    let create = write_ops(
        root,
        "create.json",
        json!({"ops": [{"op": "create", "parent": "FR-07", "type": "_std::docs::ac", "id": "AC-LOAN-3", "fields": {"statement": {"kind": "string", "value": "Additional criterion."}}}]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &create, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json = parse_json(&out);
    // The new leaf needs no acknowledgement; the parent that gained a child does,
    // and so does the one that refers to that parent.
    assert!(json["data"]["ack_needed"].as_array().unwrap().is_empty());
    let stale: Vec<&str> = json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(stale, vec!["ADR-CARD-2", "FR-07"]);
    let text = fs::read_to_string(&fr_path).unwrap();
    let parsed = parse_file_str("requirements/FR-07.dall", &text).unwrap();
    let created = parsed
        .root
        .children
        .iter()
        .find(|child| child.id == "AC-LOAN-3")
        .expect("created child");
    assert!(explicit_nid(created).is_some());
    assert!(explicit_hash(created).is_some());
    assert!(explicit_ack(created).is_none(), "create never auto-acks");
}

#[test]
fn get_context_and_refs_expose_subtree_hash_and_ack_state() {
    let project = TempDir::copy_of("demo");
    let root = project.path();

    let get = parse_json(&run(root, &["get", "FR-07", "--json"]));
    let node = &get["data"]["node"];
    let expected = subtree_hash(root, "FR-07");
    assert_eq!(node["subtree_hash"], expected);
    assert_eq!(node["ack"], expected);
    assert_eq!(node["ack_status"], "ok");
    assert_eq!(node["needs_ack"], true);
    assert!(node["fields"]
        .as_array()
        .unwrap()
        .iter()
        .all(|field| field["field"] != "_nid" && field["field"] != "_hash" && field["field"] != "_ack"));

    let leaf = parse_json(&run(root, &["get", "AC-LOAN-1", "--json"]));
    assert_eq!(leaf["data"]["node"]["needs_ack"], false);
    assert_eq!(leaf["data"]["node"]["ack_status"], "ok");
    assert_eq!(leaf["data"]["node"]["ack"], Value::Null);

    let refs = parse_json(&run(root, &["refs", "FR-07", "--json"]));
    assert_eq!(refs["data"]["subtree_hash"], expected);
    assert_eq!(refs["data"]["hash"], node["hash"]);
    assert_eq!(refs["data"]["ack_status"], "ok");

    let context = parse_json(&run(root, &["context", "FR-07", "--json"]));
    let text = context["data"]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("subtree_hash: {expected}")),
        "{text}"
    );
    assert!(text.contains("ack_status: ok"), "{text}");
    assert!(text.contains("needs_ack: true"), "{text}");
    assert!(text.contains("ack: h2_"), "{text}");

    let human = run(root, &["get", "FR-07"]);
    let human_text = String::from_utf8_lossy(&human.stdout);
    assert!(
        human_text.contains(&format!("subtree_hash: {expected}")),
        "{human_text}"
    );
    assert!(human_text.contains("ack_status: ok"), "{human_text}");
}

#[test]
fn subtree_hash_over_a_project_ignores_rename_but_not_retarget_or_move() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let adr_path = root.join("decisions/ADR-CARD-2.dall");
    let fr_path = root.join("requirements/FR-07.dall");

    // Renaming a referenced node leaves nothing to review: references hash the
    // `_nid` and the content of the target, and its own `_ack` is kept.
    let rename = write_ops(
        root,
        "rename.json",
        json!({"ops": [{"op": "rename", "id": "ADR-CARD-2", "new_id": "ADR-CARD-9"}]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &rename, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let rename_json = parse_json(&out);
    let stale: Vec<&str> = rename_json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert!(stale.is_empty(), "{stale:?}");
    assert_eq!(rename_json["data"]["kept_acks"], 1);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
    assert!(fs::read_to_string(&adr_path)
        .unwrap()
        .contains("  relates: @FR-07 as relates_to\n"));
    assert!(fs::read_to_string(&fr_path)
        .unwrap()
        .contains("  relates: @ADR-CARD-9 as constrained_by\n"));

    // Re-pointing a reference to another node invalidates the referrer only.
    ack_all_pending(root);
    let retarget = write_ops(
        root,
        "retarget.json",
        json!({"ops": [
            {"op": "remove", "id": "FR-07", "field": "derives_from"},
            {"op": "add", "id": "FR-07", "field": "derives_from", "value": {"kind": "ref", "id": "BOOK-RETURN"}}
        ]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &retarget, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let retarget_json = parse_json(&out);
    let stale: Vec<&str> = retarget_json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(stale, vec!["FR-07"], "retargeting invalidates the referrer");

    // Moving a child invalidates both parents and leaves the moved node valid.
    ack_all_pending(root);
    let moved_hash_before = subtree_hash(root, "BOOK-LOAN.ACTIVITY-2");
    let move_ops = write_ops(
        root,
        "move.json",
        json!({"ops": [{"op": "move", "id": "BOOK-LOAN.ACTIVITY-2", "parent": "BOOK-RETURN", "after": "BOOK-RETURN.ACTIVITY-1"}]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &move_ops, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let move_json = parse_json(&out);
    let stale: Vec<&str> = move_json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        stale,
        vec!["BOOK-LOAN", "BOOK-RETURN", "FR-07"],
        "both parents and the one that refers to them change, the moved node does not: {stale:?}"
    );
    assert_eq!(
        subtree_hash(root, "BOOK-LOAN.ACTIVITY-2"),
        moved_hash_before
    );

    // Reordering children changes the parent as well.
    ack_all_pending(root);
    let reorder = write_ops(
        root,
        "reorder.json",
        json!({"ops": [{"op": "move", "id": "BOOK-LOAN.CHECK-1", "parent": "BOOK-LOAN", "position": "start"}]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &reorder, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let reorder_json = parse_json(&out);
    let stale: Vec<&str> = reorder_json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        stale,
        vec!["BOOK-LOAN"],
        "child order is part of h2: {stale:?}"
    );
}

/// Acknowledge every pending node of the project so later steps start clean.
fn ack_all_pending(root: &Path) {
    let index = ack_index(root);
    let pending: Vec<String> = index
        .entries()
        .iter()
        .filter(|entry| entry.status != documentall::operations::ack_index::AckStatus::Ok)
        .map(|entry| format!("{}={}", entry.id, entry.subtree_hash))
        .collect();
    if pending.is_empty() {
        return;
    }
    let out = run_ack_batch(root, &pending, &["--limit", "200"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let clean = run(root, &["check", "--strict", "--json"]);
    assert_eq!(
        exit_code(&clean),
        0,
        "{}",
        String::from_utf8_lossy(&clean.stdout)
    );
}

#[test]
fn fmt_keeps_ack_in_canonical_reserved_order() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
    let canonical = fs::read_to_string(&fr_path).unwrap();
    let ack_line = canonical
        .lines()
        .find(|line| line.trim_start().starts_with("_ack:"))
        .map(|line| format!("{line}\n"))
        .expect("demo FR-07 carries an acknowledgement");
    let moved = canonical.replace(&ack_line, "").replace(
        "  derives_from: @BOOK-LOAN\n",
        &format!("  derives_from: @BOOK-LOAN\n{ack_line}"),
    );
    assert_ne!(moved, canonical);
    fs::write(&fr_path, &moved).unwrap();

    let check = run(root, &["fmt", "--json"]);
    assert_eq!(exit_code(&check), 1);
    let check_json = parse_json(&check);
    assert_eq!(
        check_json["data"]["changed_files"],
        json!(["requirements/FR-07.dall"])
    );

    let write = run(root, &["fmt", "--write", "--json"]);
    assert_eq!(
        exit_code(&write),
        0,
        "{}",
        String::from_utf8_lossy(&write.stdout)
    );
    let fixed = fs::read_to_string(&fr_path).unwrap();
    assert_eq!(
        fixed, canonical,
        "canonical order is _nid, _hash, _ack first"
    );
    let clean = run(root, &["fmt", "--json"]);
    assert_eq!(exit_code(&clean), 0);

    // The shipped examples are canonical and fully acknowledged.
    for example in [
        "tests/fixtures/projects/demo",
        "tests/fixtures/projects/library",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(example);
        let out = run(&path, &["fmt", "--json"]);
        assert_eq!(exit_code(&out), 0, "{example}");
        let out = run(&path, &["check", "--strict", "--json"]);
        assert_eq!(
            exit_code(&out),
            0,
            "{example}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

const NOTES: &str = "_type note {\n  child: note\n\n  _field body {\n    kind: prose\n  }\n\n  _field see {\n    kind: ref\n    many: true\n  }\n}\n";

fn notes(files: &[(&str, &str)]) -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", NOTES);
    for (id, body) in files {
        write_doc(project.path(), &format!("{id}.dall"), &format!("note {id} {{\n{body}\n}}\n"));
    }
    project
}

fn apply(root: &Path, ops: Value) -> Value {
    let file = write_ops(root, "ops.json", json!({ "ops": ops }));
    let out = run(root, &["apply", "--write", "--ops", &file, "--json"]);
    let result = parse_json(&out);
    assert_eq!(exit_code(&out), 0, "{result}");
    result["data"].clone()
}

fn prose(id: &str, text: &str) -> Value {
    json!({"op": "set", "id": id, "field": "body", "value": {"kind": "prose", "value": text}})
}

fn ids(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect()
}

fn unresolved(root: &Path) -> Vec<String> {
    let found = parse_json(&run(root, &["check", "--json"]));
    let all = found["diagnostics"].as_array().unwrap().iter();
    all.filter(|item| item["code"] == "W-MENTION-UNRESOLVED")
        .map(|item| item["message"].as_str().unwrap().split_whitespace().nth(1).unwrap().to_string())
        .collect()
}

#[test]
fn a_change_reaches_whoever_points_to_it_and_stops_there() {
    // C -> B -> A -> C: a circle, and A has a child.
    let project = notes(&[
        ("A", "  see: @C\n\n  note A1 {\n    body: \"one\"\n  }"),
        ("B", "  body: \"As @A says.\""),
        ("C", "  see: @B"),
        ("D", "  body: \"Alone, `@A` is code.\""),
    ]);
    let root = project.path();
    ack_all_pending(root);
    assert_eq!(ack_index(root).entry("D").unwrap().needs_ack, false);

    let done = apply(root, json!([prose("A1", "two")]));
    assert_eq!(ids(&done["stale_acks"]), ["A", "B"], "{done}");
    assert_eq!(done["stale_acks"][1]["changed"], json!(["A"]));
    let context = parse_json(&run(root, &["context", "B", "--json"]));
    assert!(context["data"]["text"].as_str().unwrap().contains("mention @A [stale]"), "{context}");

    // Reviewing B without changing it leaves C as it was.
    ack_all_pending(root);
    let done = apply(root, json!([prose("B", "As @A1 says.")]));
    assert_eq!(ids(&done["stale_acks"]), ["B", "C"], "{done}");
}

#[test]
fn a_mention_without_a_node_is_accepted_by_name_and_only_while_it_has_none() {
    let project = notes(&[("A", ""), ("B", "  body: \"Thanks @someone, see @NEW.\"")]);
    let root = project.path();
    assert_eq!(unresolved(root), ["@NEW", "@someone"]);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 1);

    let ack = |names: &[&str]| {
        let at = subtree_hash(root, "B");
        let mut args = vec!["review", "ack", "--write", "B", "--at", at.as_str(), "--json"];
        args.extend(names.iter().flat_map(|name| ["--as-text", *name]));
        let out = run(root, &args);
        (exit_code(&out), parse_json(&out)["diagnostics"].to_string())
    };
    let (code, refused) = ack(&[]);
    assert!(code == 1 && refused.contains("E-ACK-UNRESOLVED"), "{refused}");
    assert!(refused.contains("--as-text @NEW --as-text @someone"), "{refused}");
    let (code, refused) = ack(&["@someone"]);
    assert!(code == 1 && refused.contains("@NEW") && !refused.contains("@someone"), "{refused}");
    assert_eq!(ack(&["@someone", "NEW"]).0, 0);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0, "accepted: nothing to say");

    // A node takes the name: what was accepted is no longer so.
    let done = apply(root, json!([{"op": "create", "type": "note", "id": "NEW", "fields": {}, "file": "NEW.dall"}]));
    assert_eq!(ids(&done["stale_acks"]), ["B"]);
    assert_eq!(done["stale_acks"][0]["changed"], json!(["NEW"]));
    assert_eq!(unresolved(root), ["@someone"]);
    assert_eq!(ack(&["someone"]).0, 0);

    // It goes away, and the mention is left without a node.
    let done = apply(root, json!([{"op": "delete", "id": "NEW"}]));
    assert_eq!(ids(&done["stale_acks"]), ["B"]);
    assert_eq!(unresolved(root), ["@NEW", "@someone"]);

    // Introduced together with its node, it is a reference like any other.
    apply(root, json!([
        prose("B", "See @LATER."),
        {"op": "create", "type": "note", "id": "LATER", "fields": {}, "file": "LATER.dall"}
    ]));
    assert!(unresolved(root).is_empty());
    assert_eq!(ack(&[]).0, 0);
}

#[test]
fn acknowledging_a_node_answers_for_the_mentions_of_its_children() {
    let project = notes(&[("A", "  note A1 {\n    body: \"By @someone.\"\n  }")]);
    let root = project.path();
    assert_eq!(unresolved(root), ["@someone"]);
    let at = subtree_hash(root, "A");
    let refused = run(root, &["review", "ack", "--write", "A", "--at", &at]);
    assert_eq!(exit_code(&refused), 1);
    assert_eq!(exit_code(&run(root, &["review", "ack", "--write", "A", "--at", &at, "--as-text", "@someone"])), 0);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);
}

#[test]
fn a_rename_keeps_what_was_read_and_nothing_else() {
    let project = notes(&[
        ("A", "  body: \"one\"\n\n  note A1 {\n  }"),
        ("B", "  body: \"As @A says.\""),
        ("C", "  see: @B"),
        ("D", "  see: @C\n  body: \"two\""),
        ("E", "  see: @A\n  body: \"Pending.\""),
    ]);
    let root = project.path();
    ack_all_pending(root);
    write_doc(root, "F.dall", "note F {\n  body: \"Thanks @Someone.\"\n}\n");
    let at = subtree_hash(root, "F");
    assert_eq!(exit_code(&run(root, &["review", "ack", "--write", "F", "--at", &at, "--as-text", "Someone"])), 0);
    apply(root, json!([prose("E", "Nobody read this.")]));

    // The batch also changes what D says, so only D has to be read.
    let done = apply(root, json!([{"op": "rename", "id": "A", "new_id": "Z"}, prose("D", "three")]));
    assert_eq!(ids(&done["stale_acks"]), ["D"], "{done}");
    // Z by its name, B because it mentions it and C because it refers to B.
    assert_eq!(done["kept_acks"], 3, "{done}");
    let index = ack_index(root);
    let stale: Vec<String> = index.stale().into_iter().map(|entry| entry.id).collect();
    assert_eq!(stale, ["D", "E"], "what was pending still is");

    // A mention accepted as text would become a reference.
    let done = apply(root, json!([{"op": "rename", "id": "C", "new_id": "Someone"}]));
    assert_eq!(ids(&done["stale_acks"]), ["F"], "{done}");
}

#[test]
fn a_move_is_told_apart_from_a_change() {
    let project = notes(&[
        ("A", "  note A1 {\n    body: \"one\"\n  }\n\n  note A2 {\n  }"),
        ("B", "  note B1 {\n    body: \"two\"\n  }"),
        ("C", "  see: @A"),
        ("D", "  see: @B"),
    ]);
    let root = project.path();
    ack_all_pending(root);
    let done = apply(root, json!([{"op": "move", "id": "A1", "parent": "B"}, prose("B1", "three")]));
    let causes: Vec<(&str, &Value)> = done["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["id"].as_str().unwrap(), &entry["cause"]))
        .collect();
    let (moved, changed) = (json!("move"), Value::Null);
    assert_eq!(causes, [("A", &moved), ("B", &changed), ("C", &moved), ("D", &changed)], "{done}");
}

/// What the first version of the hash saw of the project.
struct Nids(Vec<(String, String)>);

impl Surroundings for Nids {
    fn target(&self, _from: &Node, id: &str) -> Option<String> {
        self.0.iter().find(|(known, _)| known == id).map(|(_, nid)| nid.clone())
    }
}

#[test]
fn review_list_warns_about_unused_types_but_not_composed_components() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type base {\n}\n\n_type compound + base {\n  _field own {\n    kind: string\n  }\n}\n\n_type unused {\n}\n",
    );
    write_doc(root, "C.dall", "compound C {\n  own: \"x\"\n}\n");

    let review = parse_json(&run(root, &["review", "list", "--json"]));
    assert_eq!(review["ok"], true, "{review}");
    assert_eq!(review["data"]["unused"], 1, "{review}");
    assert_eq!(review["data"]["unused_types"], json!(["unused"]), "{review}");
    assert_eq!(codes(&review), ["W-TYPE-UNUSED"], "{review}");
    let found = diagnostic(&review, "W-TYPE-UNUSED").unwrap();
    assert_eq!(found["severity"], "warning", "{found}");
    assert_eq!(found["node"], "unused", "{found}");
    assert_eq!(found["file"], "types.dall", "{found}");
    assert!(found["line"].as_u64().is_some(), "{found}");
    assert!(found["message"].as_str().unwrap().contains("unused"), "{found}");

    let human = String::from_utf8_lossy(&run(root, &["review", "list"]).stdout).into_owned();
    assert!(human.contains("W-TYPE-UNUSED") && human.contains("unused"), "{human}");
    assert!(!human.contains("'base'") && !human.contains("'compound'"), "{human}");

    // A document of the type is enough to stop reporting it.
    write_doc(root, "U.dall", "unused U {\n}\n");
    let review = parse_json(&run(root, &["review", "list", "--json"]));
    assert_eq!(review["data"]["unused"], 0, "{review}");
    assert_eq!(review["data"]["unused_types"], json!([]), "{review}");
    assert!(diagnostic(&review, "W-TYPE-UNUSED").is_none(), "{review}");
}

#[test]
fn acks_of_an_earlier_version_are_said_once_and_migrated() {
    let project = notes(&[
        ("A", "  body: \"one\"\n\n  note A1 {\n  }"),
        ("B", "  see: @A"),
        ("C", "  see: @A\n  body: \"Thanks @someone.\""),
        ("D", "  see: @A"),
    ]);
    let root = project.path();
    let loaded = load_project(root).unwrap();
    let nids = loaded.all_nodes().into_iter().map(|node| (node.id.clone(), explicit_nid(node).unwrap().to_string()));
    let nids = Nids(nids.collect());
    for id in ["A", "B", "C"] {
        let old = subtree_hashes_v1(loaded.find_node(id).unwrap(), &nids).remove(0);
        overwrite_ack(root, &format!("{id}.dall"), id, &old);
    }
    overwrite_ack(root, "D.dall", "D", "h2_00000000000000000000000000000000");

    crate::from_export::assert_same_answers(root);
    let found = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(found["data"]["by_code"]["W-ACK-VERSION"], 1, "{found}");
    let said = diagnostic(&found, "W-ACK-VERSION").unwrap()["message"].as_str().unwrap();
    assert!(said.starts_with("3 acknowledgement(s)") && said.contains("dall review ack --migrate"), "{said}");
    assert_eq!(diagnostic(&found, "W-REF-STALE").unwrap()["node"], "D", "the only one that does not match");
    assert_eq!(found["data"]["by_code"]["W-REF-STALE"], 1);

    for args in [vec!["review", "list", "--json"], vec!["review", "list", "--stale", "--json"]] {
        let queue = parse_json(&run(root, &args));
        assert_eq!(queue["data"]["stale"], 4);
        let entries = queue["data"]["entries"].as_array().unwrap();
        let outdated: Vec<_> = entries.iter().filter(|entry| entry["status"] == "outdated").collect();
        assert_eq!(outdated.len(), 3);
        assert!(outdated.iter().any(|entry| entry["id"] == "A"));
    }
    let explain = parse_json(&run(root, &["review", "explain", "C", "--json"]));
    assert_eq!(explain["data"]["dependencies"], json!(["A"]));
    assert_eq!(explain["data"]["unresolved"], json!(["someone"]));
    assert_eq!(explain["data"]["pending_dependencies"], json!([{"id":"A","status":"outdated"}]));
    project.write("empty.json", r#"{"ops":[]}"#);
    let summary = parse_json(&run(root, &["apply", "--ops", "empty.json", "--summary", "--json"]));
    assert_eq!(summary["data"]["previous_stale"], 4);
    assert_eq!(summary["data"]["stale"], 4);
    assert_eq!(summary["data"]["new_stale"], 0);
    assert_eq!(summary["omitted_diagnostics"]["W-ACK-VERSION"], 1);

    for args in [
        vec!["review", "ack", "--write", "--migrate", "A"],
        vec!["review", "ack", "--write", "--migrate", "--limit", "3"],
    ] {
        assert_eq!(exit_code(&run(root, &args)), 2, "{args:?}");
    }
    let before = project.read("A.dall");
    let tried = parse_json(&run(root, &["review", "ack", "--migrate", "--json"]));
    assert_eq!((&tried["data"]["migrated"], &tried["data"]["dry_run"]), (&json!(2), &json!(true)), "{tried}");
    assert_eq!(tried["data"]["skipped"], json!([{"id": "C", "unresolved": ["someone"]}]));
    assert_eq!(project.read("A.dall"), before);

    let text = run(root, &["review", "ack", "--write", "--migrate"]);
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("skipped C: @someone") && text.contains("migrated: 2"), "{text}");
    let named = parse_json(&run(root, &["review", "ack", "--write", "--migrate", "--as-text", "someone", "--json"]));
    assert_eq!(named["data"]["migrated"], 1, "{named}");
    let left = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(left["data"]["by_code"], json!({"W-REF-STALE": 1}), "nobody read D: {left}");
}
