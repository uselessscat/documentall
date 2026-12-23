//! Anti-rot contract tests: derived subtree hashes (`h2_`), inline `_ack`,
//! the `ack` command, `--strict` promotion and the `apply` acknowledgement
//! preview.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use documentall::format::serialize_file;
use documentall::identity::{
    explicit_ack, explicit_hash, explicit_nid, materialize_hash, set_ack, set_nid,
};
use documentall::model::Node;
use documentall::operations::ack::AckIndex;
use documentall::syntax::parse_file_str;
use documentall::validate::load_project;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempProject {
    path: PathBuf,
}

impl TempProject {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let count = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "documentall-ack-test-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        copy_dir_all(&demo_dir(), &path);
        Self { path }
    }

    fn empty(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let count = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "documentall-ack-empty-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn demo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo")
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_documentall"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn parse_json(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not valid JSON: {err}\nstdout:\n{stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn exit_code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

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
    let project = load_project(root, None).expect("project loads");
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
    let mut args: Vec<&str> = vec!["ack"];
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
    let project = TempProject::new("states");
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
    remove_ack(root, "requirements/FR-14.dall", "FR-14");
    let missing = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&missing), 0, "warnings do not fail by default");
    let missing_json = parse_json(&missing);
    assert_eq!(missing_json["ok"], true);
    assert_eq!(missing_json["data"]["warnings"], 1);
    assert_eq!(missing_json["data"]["pending_acks"], 1);
    let found = diagnostic(&missing_json, "W-ACK-MISSING").expect("W-ACK-MISSING");
    assert_eq!(found["severity"], "warning");
    assert_eq!(found["node"], "FR-14");
    let current = subtree_hash(root, "FR-14");
    let message = found["message"].as_str().unwrap();
    assert!(message.contains(&current), "{message}");
    assert!(message.contains("documentall context FR-14"), "{message}");
    assert!(
        message.contains(&format!("documentall ack FR-14 --at {current}")),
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
        "requirements/FR-14.dall",
        "FR-14",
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
    assert!(message.contains("ADR.PRIV-2.relates"), "{message}");
    assert!(message.contains("documentall context FR-14"), "{message}");
    let stale_strict = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&stale_strict), 1);
    assert_eq!(
        diagnostic(&parse_json(&stale_strict), "W-REF-STALE").unwrap()["severity"],
        "error"
    );

    // A leaf without incoming references needs no `_ack` at all.
    assert!(explicit_ack(&{
        let text = fs::read_to_string(root.join("requirements/FR-14.dall")).unwrap();
        let parsed = parse_file_str("requirements/FR-14.dall", &text).unwrap();
        parsed.root.children[0].clone()
    })
    .is_none());

    // Acknowledging again makes both plain and strict checks clean.
    let out = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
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
    let project = TempProject::new("ack-write");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let acked_original = fs::read_to_string(&fr_path).unwrap();

    remove_ack(root, "requirements/FR-14.dall", "FR-14");
    let missing_text = fs::read_to_string(&fr_path).unwrap();
    assert_ne!(missing_text, acked_original);
    let revision_missing = parse_json(&run(root, &["check", "--json"]))["revision"]
        .as_str()
        .unwrap()
        .to_string();

    let get = parse_json(&run(root, &["get", "FR-14", "--json"]));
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
        let out = run(root, &["ack", "FR-14", "--at", bad, "--json"]);
        assert_eq!(exit_code(&out), 1, "at={bad}");
        let json = parse_json(&out);
        assert_eq!(json["ok"], false);
        assert!(
            codes(&json).contains(&"E-ACK-HASH-MISMATCH".to_string()),
            "{json}"
        );
        assert_eq!(fs::read_to_string(&fr_path).unwrap(), missing_text);
    }

    // `--dry-run` previews the canonical rewrite and writes nothing.
    let dry = run(
        root,
        &["ack", "FR-14", "--at", &current, "--dry-run", "--json"],
    );
    assert_eq!(exit_code(&dry), 0);
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["data"]["dry_run"], true);
    assert_eq!(
        dry_json["data"]["changed_files"],
        json!(["requirements/FR-14.dall"])
    );
    assert!(dry_json["data"]["diff"]
        .as_str()
        .unwrap()
        .contains(&format!("+  _ack: {current}")));
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), missing_text);
    let dry_again = run(
        root,
        &["ack", "FR-14", "--at", &current, "--dry-run", "--json"],
    );
    assert_eq!(dry.stdout, dry_again.stdout, "dry-run is deterministic");

    // Writing only touches the reserved `_ack` line.
    let out = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json = parse_json(&out);
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["dry_run"], false);
    assert_eq!(json["data"]["acked"][0]["id"], "FR-14");
    assert_eq!(json["data"]["acked"][0]["nid"], nid);
    assert_eq!(json["data"]["acked"][0]["subtree_hash"], current);
    assert_eq!(
        json["data"]["changed_files"],
        json!(["requirements/FR-14.dall"])
    );
    let written = fs::read_to_string(&fr_path).unwrap();
    assert_eq!(
        written, acked_original,
        "acknowledging restores exactly the canonical bytes"
    );
    let parsed = parse_file_str("requirements/FR-14.dall", &written).unwrap();
    let fr = &parsed.root;
    assert_eq!(explicit_ack(fr), Some(current.as_str()));
    assert!(explicit_nid(fr).is_some());
    assert_eq!(
        explicit_hash(fr).unwrap(),
        documentall::identity::node_hash(fr)
    );
    assert!(written.contains("  relates: @ADR.PRIV-2 as constrained_by\n"));
    let position = |needle: &str| written.find(needle).unwrap();
    assert!(position("_nid:") < position("_hash:"));
    assert!(position("_hash:") < position("_ack:"));
    assert!(position("_ack:") < position("derives_from:"));

    // Idempotent: acknowledging an up-to-date node changes nothing.
    let again = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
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
    let project = TempProject::new("ack-batch");
    let root = project.path();

    remove_ack(root, "processes/ADMISION.dall", "BP.AD.PR-3");
    remove_ack(root, "processes/ADMISION.dall", "BP.AD.PR-3.ACT-1");
    remove_ack(root, "requirements/FR-14.dall", "FR-14");
    let admision_before = fs::read_to_string(root.join("processes/ADMISION.dall")).unwrap();
    let fr_before = fs::read_to_string(root.join("requirements/FR-14.dall")).unwrap();
    let pairs = vec![
        format!("BP.AD.PR-3={}", subtree_hash(root, "BP.AD.PR-3")),
        format!(
            "BP.AD.PR-3.ACT-1={}",
            subtree_hash(root, "BP.AD.PR-3.ACT-1")
        ),
        format!("FR-14={}", subtree_hash(root, "FR-14")),
    ];

    // One wrong hash in a batch aborts the whole batch without writing.
    let mut bad_batch = pairs.clone();
    bad_batch[1] = "BP.AD.PR-3.ACT-1=h2_00000000000000000000000000000000".to_string();
    let out = run_ack_batch(root, &bad_batch, &[]);
    assert_eq!(exit_code(&out), 1);
    assert!(codes(&parse_json(&out)).contains(&"E-ACK-HASH-MISMATCH".to_string()));
    assert_eq!(
        fs::read_to_string(root.join("processes/ADMISION.dall")).unwrap(),
        admision_before
    );
    assert_eq!(
        fs::read_to_string(root.join("requirements/FR-14.dall")).unwrap(),
        fr_before
    );

    // Usage errors: no targets, no proof of reading, mixed forms, duplicates.
    let mixed_at = run(
        root,
        &[
            "ack",
            "FR-14",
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
    for args in [vec!["ack", "--json"], vec!["ack", "FR-14", "--json"]] {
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
    assert_eq!(acked, vec!["BP.AD.PR-3", "BP.AD.PR-3.ACT-1", "FR-14"]);
    assert_eq!(
        json["data"]["changed_files"],
        json!(["processes/ADMISION.dall", "requirements/FR-14.dall"])
    );
    let admision = fs::read_to_string(root.join("processes/ADMISION.dall")).unwrap();
    assert_eq!(
        admision.matches("_ack:").count(),
        admision_before.matches("_ack:").count() + 2,
        "{admision}"
    );
    assert!(admision.contains(&format!(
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
    let project = TempProject::new("ack-limit");
    let root = project.path();
    fs::write(
        root.join("documentall.toml"),
        "name = \"documentall-demo\"\nschema = 2\nack_limit = 1\n",
    )
    .unwrap();
    remove_ack(root, "requirements/FR-14.dall", "FR-14");
    remove_ack(root, "processes/SEGUIMIENTO.dall", "BP.AD.PR-4");
    let fr = subtree_hash(root, "FR-14");
    let pr4 = subtree_hash(root, "BP.AD.PR-4");
    let before_fr = fs::read_to_string(root.join("requirements/FR-14.dall")).unwrap();
    let before_pr = fs::read_to_string(root.join("processes/SEGUIMIENTO.dall")).unwrap();

    let batch = vec![format!("FR-14={fr}"), format!("BP.AD.PR-4={pr4}")];
    let out = run_ack_batch(root, &batch, &[]);
    assert_eq!(exit_code(&out), 1);
    let json = parse_json(&out);
    assert!(codes(&json).contains(&"E-ACK-LIMIT".to_string()), "{json}");
    assert_eq!(
        fs::read_to_string(root.join("requirements/FR-14.dall")).unwrap(),
        before_fr
    );
    assert_eq!(
        fs::read_to_string(root.join("processes/SEGUIMIENTO.dall")).unwrap(),
        before_pr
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

    // The effective limit is exposed by `schema --json`.
    let schema = parse_json(&run(root, &["schema", "--json"]));
    assert_eq!(schema["data"]["ack_limit"], 1);
    assert_eq!(schema["data"]["ack_limit_default"], 30);
}

#[test]
fn ack_default_limit_of_thirty_is_enforced() {
    let project = TempProject::empty("default-limit");
    let root = project.path();
    fs::write(
        root.join("documentall.toml"),
        "name = \"acks\"\nschema = 2\n",
    )
    .unwrap();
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
    let project = TempProject::new("ack-errors");
    let root = project.path();

    let missing = run(
        root,
        &[
            "ack",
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
            "ack",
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
        "decisions/ADR.PRIV-2.dall",
        "ADR.PRIV-2",
        "h2_00000000000000000000000000000000",
    );
    edit_doc(root, "decisions/ADR.PRIV-2.dall", |node| {
        node.fields.retain(|field| field.key != "title");
    });
    let invalid_bytes = fs::read(root.join("decisions/ADR.PRIV-2.dall")).unwrap();
    let broken = run(
        root,
        &[
            "ack",
            "ADR.PRIV-2",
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
        fs::read(root.join("decisions/ADR.PRIV-2.dall")).unwrap(),
        invalid_bytes,
        "an invalid project is never acknowledged"
    );
}

#[cfg(unix)]
#[test]
fn ack_is_atomic_and_leaves_no_residue_when_the_write_fails() {
    let project = TempProject::new("ack-atomic");
    let root = project.path();
    remove_ack(root, "requirements/FR-14.dall", "FR-14");
    let current = subtree_hash(root, "FR-14");
    let fr_path = root.join("requirements/FR-14.dall");
    let before = fs::read(&fr_path).unwrap();

    let directory = root.join("requirements");
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
    let out = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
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
    let ok = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
    assert_eq!(exit_code(&ok), 0);
    assert_ne!(fs::read(&fr_path).unwrap(), before);
}

#[test]
fn apply_previews_pending_acks_never_rewrites_ack_and_strict_blocks() {
    let project = TempProject::new("apply-acks");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read_to_string(&fr_path).unwrap();
    let old_ack = explicit_ack(
        &parse_file_str("requirements/FR-14.dall", &original)
            .unwrap()
            .root,
    )
    .unwrap()
    .to_string();

    let ops = write_ops(
        root,
        "set.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );

    // Dry-run reports the node that will need a new acknowledgement.
    let dry = run(root, &["apply", "--dry-run", "--ops", &ops, "--json"]);
    assert_eq!(exit_code(&dry), 0);
    let dry_json = parse_json(&dry);
    let stale = dry_json["data"]["stale_acks"].as_array().unwrap();
    assert_eq!(stale.len(), 1, "{dry_json}");
    assert_eq!(stale[0]["id"], "FR-14");
    assert_eq!(stale[0]["ack"], old_ack);
    assert!(stale[0]["subtree_hash"]
        .as_str()
        .unwrap()
        .starts_with("h2_"));
    assert_ne!(stale[0]["subtree_hash"], stale[0]["ack"]);
    assert_eq!(stale[0]["incoming"][0]["from"], "ADR.PRIV-2");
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
    assert_eq!(pending["data"]["pending_acks"], 1);
    assert!(codes(&pending).contains(&"W-REF-STALE".to_string()));

    // Acknowledging the new subtree hash clears the project again.
    let current = subtree_hash(root, "FR-14");
    assert_ne!(current, old_ack);
    let ack = run(root, &["ack", "FR-14", "--at", &current, "--json"]);
    assert_eq!(exit_code(&ack), 0);
    let check = run(root, &["check", "--strict", "--json"]);
    assert_eq!(exit_code(&check), 0);
}

#[test]
fn apply_rejects_ack_as_an_op_field_and_create_leaves_new_nodes_unacknowledged() {
    let project = TempProject::new("apply-ack-field");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();

    for (ops, code) in [
        (
            json!({"ops": [{"op": "set", "id": "FR-14", "field": "_ack", "value": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "add", "id": "FR-14", "field": "_ack", "value": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "remove", "id": "FR-14", "field": "_ack"}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_ack": {"kind": "bare", "value": "h2_00000000000000000000000000000000"}}}]}),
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
        json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-FR-14-3", "fields": {"statement": {"kind": "string", "text": "Additional criterion."}}}]}),
    );
    let out = run(root, &["apply", "--write", "--ops", &create, "--json"]);
    assert_eq!(
        exit_code(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json = parse_json(&out);
    // The new leaf needs no acknowledgement; the parent that gained a child does.
    assert!(json["data"]["ack_needed"].as_array().unwrap().is_empty());
    let stale: Vec<&str> = json["data"]["stale_acks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(stale, vec!["FR-14"]);
    let text = fs::read_to_string(&fr_path).unwrap();
    let parsed = parse_file_str("requirements/FR-14.dall", &text).unwrap();
    let created = parsed
        .root
        .children
        .iter()
        .find(|child| child.id == "AC-FR-14-3")
        .expect("created child");
    assert!(explicit_nid(created).is_some());
    assert!(explicit_hash(created).is_some());
    assert!(explicit_ack(created).is_none(), "create never auto-acks");
}

#[test]
fn get_context_and_refs_expose_subtree_hash_and_ack_state() {
    let project = TempProject::new("exposure");
    let root = project.path();

    let get = parse_json(&run(root, &["get", "FR-14", "--json"]));
    let node = &get["data"]["node"];
    let expected = subtree_hash(root, "FR-14");
    assert_eq!(node["subtree_hash"], expected);
    assert_eq!(node["ack"], expected);
    assert_eq!(node["ack_status"], "ok");
    assert_eq!(node["needs_ack"], true);
    assert!(node["fields"]
        .as_array()
        .unwrap()
        .iter()
        .all(|field| field["key"] != "_nid" && field["key"] != "_hash" && field["key"] != "_ack"));

    let leaf = parse_json(&run(root, &["get", "AC-FR-14-1", "--json"]));
    assert_eq!(leaf["data"]["node"]["needs_ack"], false);
    assert_eq!(leaf["data"]["node"]["ack_status"], "ok");
    assert_eq!(leaf["data"]["node"]["ack"], Value::Null);

    let refs = parse_json(&run(root, &["refs", "FR-14", "--json"]));
    assert_eq!(refs["data"]["subtree_hash"], expected);
    assert_eq!(refs["data"]["local_hash"], node["local_hash"]);
    assert_eq!(refs["data"]["ack_status"], "ok");

    let context = parse_json(&run(root, &["context", "FR-14", "--json"]));
    let text = context["data"]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("subtree_hash: {expected}")),
        "{text}"
    );
    assert!(text.contains("ack_status: ok"), "{text}");
    assert!(text.contains("needs_ack: true"), "{text}");
    assert!(text.contains("ack: h2_"), "{text}");

    let human = run(root, &["get", "FR-14"]);
    let human_text = String::from_utf8_lossy(&human.stdout);
    assert!(
        human_text.contains(&format!("subtree_hash: {expected}")),
        "{human_text}"
    );
    assert!(human_text.contains("ack_status: ok"), "{human_text}");
}

#[test]
fn subtree_hash_over_a_project_ignores_rename_but_not_retarget_or_move() {
    let project = TempProject::new("h2-semantics");
    let root = project.path();
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    let fr_path = root.join("requirements/FR-14.dall");

    // Renaming a referenced node invalidates only the renamed node: references
    // hash the target `_nid`, never the visible ID.
    let rename = write_ops(
        root,
        "rename.json",
        json!({"ops": [{"op": "rename", "id": "ADR.PRIV-2", "new_id": "ADR.PRIV-9"}]}),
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
    assert_eq!(stale, vec!["ADR.PRIV-9"], "only the renamed node is stale");
    assert!(fs::read_to_string(&adr_path)
        .unwrap()
        .contains("  relates: @FR-14 as relates_to\n"));
    assert!(fs::read_to_string(&fr_path)
        .unwrap()
        .contains("  relates: @ADR.PRIV-9 as constrained_by\n"));

    // Re-pointing a reference to another node invalidates the referrer only.
    ack_all_pending(root);
    let retarget = write_ops(
        root,
        "retarget.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "derives_from", "value": {"kind": "ref", "id": "BP.AD.PR-4"}}]}),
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
    assert_eq!(stale, vec!["FR-14"], "retargeting invalidates the referrer");

    // Moving a child invalidates both parents and leaves the moved node valid.
    ack_all_pending(root);
    let moved_hash_before = subtree_hash(root, "BP.AD.PR-3.ACT-2");
    let move_ops = write_ops(
        root,
        "move.json",
        json!({"ops": [{"op": "move", "id": "BP.AD.PR-3.ACT-2", "parent": "BP.AD.PR-4", "after": "BP.AD.PR-4.ACT-1"}]}),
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
        vec!["BP.AD.PR-3", "BP.AD.PR-4"],
        "both parents change, the moved node does not: {stale:?}"
    );
    assert_eq!(subtree_hash(root, "BP.AD.PR-3.ACT-2"), moved_hash_before);

    // Reordering children changes the parent as well.
    ack_all_pending(root);
    let reorder = write_ops(
        root,
        "reorder.json",
        json!({"ops": [{"op": "move", "id": "BP.AD.PR-3.BR-1", "parent": "BP.AD.PR-3", "position": "start"}]}),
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
        vec!["BP.AD.PR-3"],
        "child order is part of h2: {stale:?}"
    );
}

/// Acknowledge every pending node of the project so later steps start clean.
fn ack_all_pending(root: &Path) {
    let index = ack_index(root);
    let pending: Vec<String> = index
        .entries()
        .iter()
        .filter(|entry| entry.status != documentall::operations::ack::AckStatus::Ok)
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
    let project = TempProject::new("fmt-ack");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let canonical = fs::read_to_string(&fr_path).unwrap();
    let ack_line = canonical
        .lines()
        .find(|line| line.trim_start().starts_with("_ack:"))
        .map(|line| format!("{line}\n"))
        .expect("demo FR-14 carries an acknowledgement");
    let moved = canonical.replace(&ack_line, "").replace(
        "  derives_from: @BP.AD.PR-3\n",
        &format!("  derives_from: @BP.AD.PR-3\n{ack_line}"),
    );
    assert_ne!(moved, canonical);
    fs::write(&fr_path, &moved).unwrap();

    let check = run(root, &["fmt", "--check", "--json"]);
    assert_eq!(exit_code(&check), 1);
    let check_json = parse_json(&check);
    assert_eq!(
        check_json["data"]["changed_files"],
        json!(["requirements/FR-14.dall"])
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
    let clean = run(root, &["fmt", "--check", "--json"]);
    assert_eq!(exit_code(&clean), 0);

    // The shipped examples are canonical and fully acknowledged.
    for example in ["examples/demo", "examples/bank"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(example);
        let out = run(&path, &["fmt", "--check", "--json"]);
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
