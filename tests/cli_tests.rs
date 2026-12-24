use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use documentall::format::serialize_file;
use documentall::identity::{
    explicit_hash, explicit_nid, is_valid_hash, is_valid_nid, materialize_hash, set_nid,
};
use documentall::model::Node;
use documentall::syntax::{parse_file_str, parse_str};

#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};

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
            "documentall-test-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        copy_dir_all(&demo_dir(), &path);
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
        let file_type = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dall"))
        .current_dir(root)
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

fn write_ops(root: &Path, name: &str, ops: Value) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, serde_json::to_string(&ops).unwrap()).unwrap();
    path
}

fn stamp_missing(node: &mut Node, seed: &str, counter: &mut usize) {
    if explicit_nid(node).is_none() {
        let mut hasher = Sha256::new();
        hasher.update(seed.as_bytes());
        hasher.update(b"\0");
        hasher.update(counter.to_string().as_bytes());
        hasher.update(b"\0");
        hasher.update(node.kind.as_bytes());
        hasher.update(b"\0");
        hasher.update(node.id.as_bytes());
        *counter += 1;
        let nid = format!("n_{}", &hex::encode(hasher.finalize())[..32]);
        set_nid(node, &nid);
    }
    for child in &mut node.children {
        stamp_missing(child, seed, counter);
    }
    materialize_hash(node);
}

fn canonicalize_source(rel: &str, source: &str) -> String {
    let mut parsed = parse_file_str(rel, source).expect("fixture source should parse");
    let mut counter = 0usize;
    stamp_missing(&mut parsed.root, rel, &mut counter);
    serialize_file(&parsed).expect("fixture source should serialize")
}

fn write_doc(root: &Path, rel: &str, source: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, canonicalize_source(rel, source)).unwrap();
}

fn rewrite_doc(root: &Path, rel: &str, transform: impl FnOnce(&str) -> String) {
    let path = root.join(rel);
    let original = fs::read_to_string(&path).unwrap();
    let changed = transform(&original);
    let mut parsed = parse_file_str(rel, &changed).unwrap_or_else(|errors| {
        panic!("rewritten {rel} does not parse: {errors:?}\n---\n{changed}")
    });
    let mut counter = 0usize;
    stamp_missing(&mut parsed.root, rel, &mut counter);
    fs::write(path, serialize_file(&parsed).unwrap()).unwrap();
}

#[test]
fn check_and_get_json_demo_deterministic() {
    let project = TempProject::new("check-get");
    let root = project.path();

    let check = run(root, &["check", "--json"]);
    assert_eq!(
        exit_code(&check),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let check_json = parse_json(&check);
    assert_eq!(check_json["ok"], true);
    assert_eq!(check_json["version"], "0.1");
    assert!(check_json["revision"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(check_json["diagnostics"].as_array().unwrap().is_empty());
    assert_eq!(check_json["data"]["errors"], 0);
    assert_eq!(check_json["data"]["files"], 9);
    assert_eq!(check_json["data"]["nodes"], 17);

    let first = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(exit_code(&first), 0);
    let first_json = parse_json(&first);
    assert_eq!(first_json["ok"], true);
    let node = &first_json["data"]["node"];
    assert_eq!(node["id"], "FR-14");
    assert_eq!(node["kind"], "_std::docs::fr");
    let nid = node["nid"].as_str().unwrap();
    assert!(nid.starts_with("n_") && is_valid_nid(nid));
    let hash = node["hash"].as_str().unwrap();
    assert!(hash.starts_with("h1_") && is_valid_hash(hash));
    assert_eq!(node["local_hash"], node["hash"]);
    assert_eq!(node["file"], "requirements/FR-14.dall");
    assert!(node["span"]["end"].as_u64().unwrap() > 0);
    let children: Vec<&str> = node["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(children.contains(&"AC-FR-14-1"));
    assert!(children.contains(&"AC-FR-14-2"));
    let fields = node["fields"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .all(|f| f["key"] != "_nid" && f["key"] != "_hash"),
        "reserved fields are hidden from fields: {fields:?}"
    );
    let relates = fields.iter().find(|f| f["key"] == "relates").unwrap();
    assert_eq!(relates["value"], "@ADR.PRIV-2 as constrained_by");
    assert_eq!(relates["value_kind"], "ref");
    assert!(relates["value_span"]["start"].as_u64().is_some());

    let second = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(
        first.stdout, second.stdout,
        "get --json must be deterministic"
    );
    let check_second = run(root, &["check", "--json"]);
    assert_eq!(
        check.stdout, check_second.stdout,
        "check --json must be deterministic"
    );
}

#[test]
fn syntax_error_fails_check_and_blocks_graph_queries() {
    let project = TempProject::new("syntax");
    let root = project.path();
    fs::write(
        root.join("requirements/FR-14.dall"),
        "fr FR-14 {\n  title: \"x\"\n  # broken\n}\n",
    )
    .unwrap();

    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 1);
    let check_json = parse_json(&check);
    assert_eq!(check_json["ok"], false);
    assert!(check_json["data"].is_null());
    let diagnostics = check_json["diagnostics"].as_array().unwrap();
    let syntax = diagnostics
        .iter()
        .find(|d| d["code"] == "E-SYNTAX")
        .expect("E-SYNTAX diagnostic");
    assert_eq!(syntax["line"], 3);
    assert_eq!(syntax["severity"], "error");

    let get = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(exit_code(&get), 1);
    let get_json = parse_json(&get);
    assert_eq!(get_json["ok"], false);
    assert!(get_json["data"].is_null());
    assert!(get_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SYNTAX"));
}

#[test]
fn refs_json_outgoing_incoming_and_mentions() {
    let project = TempProject::new("refs");
    let root = project.path();
    rewrite_doc(root, "diagrams/PACIENTE.dall", |text| {
        text.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14 without a typed link.",
        )
    });

    let output = run(root, &["refs", "FR-14", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    let data = &json["data"];
    let outgoing = data["outgoing"].as_array().unwrap();
    assert!(outgoing.iter().any(|r| {
        r["field"] == "derives_from" && r["target"] == "BP.AD.PR-3" && r["role"].is_null()
    }));
    assert!(outgoing.iter().any(|r| {
        r["field"] == "relates" && r["target"] == "ADR.PRIV-2" && r["role"] == "constrained_by"
    }));
    let incoming = data["incoming"].as_array().unwrap();
    assert!(incoming.iter().any(|r| {
        r["from"] == "ADR.PRIV-2" && r["field"] == "relates" && r["role"] == "relates_to"
    }));
    assert_eq!(data["inverses"], data["incoming"]);
    let mentions = data["mentions"].as_array().unwrap();
    assert!(mentions.iter().any(|m| {
        m["node"] == "PACIENTE" && m["field"] == "statement" && m["target"] == "FR-14"
    }));
    let mut keys: Vec<(String, String, String)> = mentions
        .iter()
        .map(|m| {
            (
                m["node"].as_str().unwrap().to_string(),
                m["field"].as_str().unwrap().to_string(),
                m["target"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let before = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(before, keys.len());
}

#[test]
fn impact_json_includes_association_and_diagram_ordered() {
    let project = TempProject::new("impact");
    let root = project.path();
    let output = run(root, &["impact", "PACIENTE", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    let dependents = json["data"]["dependents"].as_array().unwrap();
    let ids: Vec<&str> = dependents
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"PACIENTE-CONSENTIMIENTO"), "{ids:?}");
    assert!(ids.contains(&"UML-CLINICA"), "{ids:?}");
    assert!(!ids.contains(&"PACIENTE"));
    for pair in dependents.windows(2) {
        let a = (
            pair[0]["distance"].as_u64().unwrap(),
            pair[0]["id"].as_str().unwrap(),
        );
        let b = (
            pair[1]["distance"].as_u64().unwrap(),
            pair[1]["id"].as_str().unwrap(),
        );
        assert!(a <= b, "ordered by distance then id: {a:?} > {b:?}");
    }
    let association = dependents
        .iter()
        .find(|d| d["id"] == "PACIENTE-CONSENTIMIENTO")
        .unwrap();
    assert_eq!(association["kind"], "_std::docs::association");
    assert_eq!(association["distance"], 1);
    assert_eq!(association["via_field"], "from");
    assert!(association["via_role"].is_null());
    assert_eq!(association["mention"], false);
}

#[test]
fn context_respects_max_bytes_and_reports_omissions() {
    let project = TempProject::new("context");
    let root = project.path();
    let small = run(root, &["context", "FR-14", "--max-bytes", "200", "--json"]);
    assert_eq!(exit_code(&small), 0);
    let small_json = parse_json(&small);
    assert_eq!(small_json["ok"], true);
    let data = &small_json["data"];
    assert_eq!(data["incomplete"], true);
    assert!(!data["omitted"].as_array().unwrap().is_empty());
    assert_eq!(data["max_bytes"], 200);
    let text = data["text"].as_str().unwrap();
    assert_eq!(
        data["bytes"].as_u64().unwrap() as usize,
        text.as_bytes().len()
    );
    assert!(text.as_bytes().len() <= 200);

    let large = run(
        root,
        &["context", "FR-14", "--max-bytes", "100000", "--json"],
    );
    assert_eq!(exit_code(&large), 0);
    let large_json = parse_json(&large);
    let data = &large_json["data"];
    assert_eq!(data["incomplete"], false);
    assert!(data["omitted"].as_array().unwrap().is_empty());
    let text = data["text"].as_str().unwrap();
    assert_eq!(
        data["bytes"].as_u64().unwrap() as usize,
        text.as_bytes().len()
    );
    assert!(text.contains("FR-14"));
    assert!(text.contains("field statement"));
    assert!(text.contains("AC-FR-14-1"));
}

#[test]
fn trace_gaps_detects_active_obligation_and_resolves_with_fr_ref() {
    let project = TempProject::new("trace");
    let root = project.path();
    let initial = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(exit_code(&initial), 0);
    let initial_json = parse_json(&initial);
    assert_eq!(initial_json["ok"], true);
    assert!(initial_json["data"]["gaps"].as_array().unwrap().is_empty());

    write_doc(
        root,
        "obligations/OBL-1.dall",
        "use _std::docs::obligation\n\n_std::docs::obligation OBL-1 {\n  title: \"Test obligation\"\n  status: active\n  statement: ```\nIt must be fulfilled.\n```\n}\n",
    );
    let gapped = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(exit_code(&gapped), 1);
    let gapped_json = parse_json(&gapped);
    assert_eq!(gapped_json["ok"], false);
    let gaps = gapped_json["data"]["gaps"].as_array().unwrap();
    assert!(!gaps.is_empty());
    assert!(gaps.iter().any(|g| {
        g["node"] == "OBL-1"
            && g["severity"] == "error"
            && g["code"].as_str().unwrap().contains("COVERAGE")
    }));

    write_doc(
        root,
        "requirements/FR-OBL.dall",
        "use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr FR-OBL {\n  title: \"Fulfill obligation\"\n  status: draft\n  statement: ```\nFulfills obligation OBL-1.\n```\n  relates: @OBL-1 as satisfies\n\n  _std::docs::ac AC-FR-OBL-1 {\n    statement: \"The obligation is fulfilled.\"\n  }\n}\n",
    );
    let resolved = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(
        exit_code(&resolved),
        0,
        "{}",
        String::from_utf8_lossy(&resolved.stdout)
    );
    let resolved_json = parse_json(&resolved);
    assert_eq!(resolved_json["ok"], true);
    assert!(resolved_json["data"]["gaps"].as_array().unwrap().is_empty());
}

#[test]
fn sources_report_current_expired_and_digest_changed() {
    let project = TempProject::new("sources");
    let root = project.path();
    let current = run(root, &["sources", "--json"]);
    assert_eq!(exit_code(&current), 0);
    let json = parse_json(&current);
    let source = json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "RFC-9110")
        .unwrap();
    assert_eq!(source["status"], "current");

    let expired = run(root, &["sources", "--as-of", "2027-12-31", "--json"]);
    assert_eq!(exit_code(&expired), 1);
    let expired_json = parse_json(&expired);
    assert_eq!(expired_json["ok"], false);
    let source = expired_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "RFC-9110")
        .unwrap();
    assert_eq!(source["status"], "expired");
    assert!(expired_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SOURCE-EXPIRED"));

    fs::write(
        root.join("assets/external/rfc9110.txt"),
        "altered content that no longer matches the digest",
    )
    .unwrap();
    let modified = run(root, &["sources", "--json"]);
    assert_eq!(exit_code(&modified), 1);
    let modified_json = parse_json(&modified);
    let source = modified_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "RFC-9110")
        .unwrap();
    assert_eq!(source["status"], "digest_changed");
    assert!(modified_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SOURCE-DIGEST-MISMATCH"));
}

#[test]
fn apply_semantic_ops_set_add_remove_create_move_rename() {
    let project = TempProject::new("apply-semantic");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    let original = fs::read(&fr_path).unwrap();
    let original_text = String::from_utf8(original.clone()).unwrap();
    let original_nid = {
        let node = parse_str("requirements/FR-14.dall", &original_text).unwrap();
        explicit_nid(&node).unwrap().to_string()
    };
    let original_hash = {
        let node = parse_str("requirements/FR-14.dall", &original_text).unwrap();
        explicit_hash(&node).unwrap().to_string()
    };

    // set dry-run + write (bare enum field).
    let set_ops = write_ops(
        root,
        "set.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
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
        "requirements/FR-14.dall"
    );
    let diff = dry_json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("-  priority: must"));
    assert!(diff.contains("+  priority: should"));
    assert_eq!(fs::read(&fr_path).unwrap(), original);

    // Invalid ops (unknown field, reserved nid, many set) reject without writing.
    for bad in [
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "missing_field", "value": {"kind": "string", "text": "x"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "_hash", "value": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "relates", "value": {"kind": "ref", "id": "ADR.PRIV-2", "role": "constrained_by"}}]}),
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}, "extra": 1}]}),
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
    let updated_node = parse_str("requirements/FR-14.dall", &updated).unwrap();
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
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "statement", "value": {"kind": "prose", "text": "Line one.\nLine two."}}]}),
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
        json!({"ops": [{"op": "add", "id": "FR-14", "field": "relates", "value": {"kind": "ref", "id": "OBL-1", "role": "satisfies"}}]}),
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
        json!({"ops": [{"op": "remove", "id": "FR-14", "field": "relates", "value": {"kind": "ref", "id": "OBL-1", "role": "satisfies"}}]}),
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
        json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-FR-14-3", "after": "AC-FR-14-1", "fields": {"statement": {"kind": "string", "value": "Additional criterion."}}}]}),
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
    let created = parse_str("requirements/FR-14.dall", &created_text).unwrap();
    let children: Vec<&str> = created.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(children, vec!["AC-FR-14-1", "AC-FR-14-3", "AC-FR-14-2"]);
    let created_child = created.find("AC-FR-14-3").unwrap();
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
        json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-FR-14-4", "fields": {"statement": {"kind": "string", "value": "Another."}}}]}),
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
        "requirements/FR-14.dall",
        fs::read_to_string(&fr_path).unwrap().as_str(),
    )
    .unwrap();
    assert_ne!(
        explicit_nid(after2.find("AC-FR-14-3").unwrap()),
        explicit_nid(after2.find("AC-FR-14-4").unwrap())
    );
    let remove_child = write_ops(
        root,
        "remove-child.json",
        json!({"ops": [{"op": "remove", "id": "AC-FR-14-4", "field": "statement"}]}),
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
        json!({"ops": [{"op": "move", "id": "AC-FR-14-2", "parent": "FR-14", "position": "start"}]}),
    );
    let moved_nid = {
        let n = parse_str("requirements/FR-14.dall", &backup).unwrap();
        explicit_nid(n.find("AC-FR-14-2").unwrap())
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
    let moved = parse_str("requirements/FR-14.dall", &moved_text).unwrap();
    let children: Vec<&str> = moved.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(children, vec!["AC-FR-14-2", "AC-FR-14-1", "AC-FR-14-3"]);
    assert_eq!(
        explicit_nid(moved.find("AC-FR-14-2").unwrap()).unwrap(),
        moved_nid
    );

    // move activity across files preserves nid, updates file and both files touched.
    let adm = root.join("processes/ADMISION.dall");
    let seg = root.join("processes/SEGUIMIENTO.dall");
    let act_nid = {
        let node = parse_str(
            "processes/ADMISION.dall",
            &fs::read_to_string(&adm).unwrap(),
        )
        .unwrap();
        explicit_nid(node.find("BP.AD.PR-3.ACT-2").unwrap())
            .unwrap()
            .to_string()
    };
    let cross_move = write_ops(
        root,
        "cross-move.json",
        json!({"ops": [{"op": "move", "id": "BP.AD.PR-3.ACT-2", "parent": "BP.AD.PR-4", "after": "BP.AD.PR-4.ACT-1"}]}),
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
    assert!(changed.contains(&"processes/ADMISION.dall"), "{changed:?}");
    assert!(
        changed.contains(&"processes/SEGUIMIENTO.dall"),
        "{changed:?}"
    );
    let seg_node = parse_str(
        "processes/SEGUIMIENTO.dall",
        &fs::read_to_string(&seg).unwrap(),
    )
    .unwrap();
    let child = seg_node.find("BP.AD.PR-3.ACT-2").unwrap();
    assert_eq!(child.file, "processes/SEGUIMIENTO.dall");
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
            "requirements/FR-14.dall",
            &fs::read_to_string(&fr_path).unwrap(),
        )
        .unwrap();
        explicit_nid(&n).unwrap().to_string()
    };
    let fr_hash_before = {
        let n = parse_str(
            "requirements/FR-14.dall",
            &fs::read_to_string(&fr_path).unwrap(),
        )
        .unwrap();
        explicit_hash(&n).unwrap().to_string()
    };
    let rename_ops = write_ops(
        root,
        "rename.json",
        json!({"ops": [{"op": "rename", "id": "FR-14", "new_id": "FR-15"}]}),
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
    let fr_node = parse_str("requirements/FR-14.dall", &fr_after).unwrap();
    assert_eq!(fr_node.id, "FR-15");
    assert_eq!(explicit_nid(&fr_node).unwrap(), fr_nid_before);
    assert_ne!(explicit_hash(&fr_node).unwrap(), fr_hash_before);
    let adr_after = fs::read_to_string(&adr_path).unwrap();
    assert!(
        adr_after.contains("  relates: @FR-15 as relates_to\n"),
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
        json!({"ops": [{"op": "rename", "id": "FR-15", "new_id": "ADR.PRIV-2"}]}),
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
    let project = TempProject::new("apply-create-file");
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
        json!({"ops": [{"op": "create", "file": "notes/FR-21.txt", "type": "_std::docs::fr", "id": "FR-21", "fields": {"title": {"kind": "string", "value": "x"}, "status": {"kind": "bare", "value": "draft"}, "statement": {"kind": "prose", "text": "x"}}}]}),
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
fn schema_json_is_pure_json_with_types_roles_coverage_and_reserved() {
    let project = TempProject::new("schema");
    let root = project.path();
    let output = run(root, &["schema", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "stdout must contain only the JSON envelope"
    );
    let json: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert!(json["revision"].as_str().unwrap().starts_with("sha256:"));
    let data = &json["data"];
    assert_eq!(data["project"], "documentall-demo");
    assert_eq!(data["name"], "documentall-demo");
    assert_eq!(
        data["reserved_fields"],
        json!(["_nid", "_hash", "_ack", "_flag"])
    );
    assert_eq!(
        data["reserved_kinds"],
        json!(["_type", "_field", "_coverage"])
    );
    assert!(data["types"].get("_std::docs::fr").is_some());
    assert!(data["types"].get("_std::docs::source").is_some());
    assert!(data["types"].get("_std::docs::diagram").is_some());
    let relates = &data["types"]["_std::docs::fr"]["fields"]["relates"];
    let roles: Vec<&str> = relates["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let targets: Vec<&str> = relates["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(roles.contains(&"satisfies"));
    assert!(targets.contains(&"_std::docs::obligation"));
    assert_eq!(
        data["types"]["_std::docs::fr"]["fields"]["relates"]["origin"],
        "_std::docs::fr"
    );
    assert!(!data["coverage"].as_array().unwrap().is_empty());
}

#[test]
fn json_commands_always_emit_parseable_envelope_on_errors() {
    let project = TempProject::new("errors-json");
    let root = project.path();
    for args in [
        vec!["get", "NO-EXISTE", "--json"],
        vec!["refs", "NO-EXISTE", "--json"],
        vec!["impact", "NO-EXISTE", "--json"],
        vec!["context", "NO-EXISTE", "--json"],
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 1, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false, "args={args:?}");
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-NOT-FOUND"));
    }
    let missing_id = run(root, &["get", "--json"]);
    assert_eq!(exit_code(&missing_id), 2);
    let json = parse_json(&missing_id);
    assert_eq!(json["ok"], false);
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-USAGE"));
}

#[test]
fn refs_filters_mentions_and_trims_trailing_punctuation() {
    let project = TempProject::new("refs-filtered");
    let root = project.path();
    rewrite_doc(root, "diagrams/PACIENTE.dall", |text| {
        text.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14. and also @ADR.PRIV-2.",
        )
    });
    let rfc = run(root, &["refs", "RFC-9110", "--json"]);
    assert_eq!(exit_code(&rfc), 0);
    let rfc_json = parse_json(&rfc);
    assert!(rfc_json["data"]["mentions"].as_array().unwrap().is_empty());
    assert!(rfc_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));

    let fr = run(root, &["refs", "FR-14", "--json"]);
    assert_eq!(exit_code(&fr), 0);
    let fr_json = parse_json(&fr);
    let mentions = fr_json["data"]["mentions"].as_array().unwrap();
    assert!(mentions.iter().any(|m| {
        m["node"] == "PACIENTE" && m["field"] == "statement" && m["target"] == "FR-14"
    }));
    assert!(!mentions.iter().any(|m| m["target"] == "FR-14."));
    assert!(!mentions.iter().any(|m| m["target"] == "ADR.PRIV-2"));

    let adr = run(root, &["refs", "ADR.PRIV-2", "--json"]);
    assert_eq!(exit_code(&adr), 0);
    let adr_json = parse_json(&adr);
    assert!(adr_json["data"]["mentions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["node"] == "PACIENTE"
            && m["field"] == "statement"
            && m["target"] == "ADR.PRIV-2"));
    assert!(adr_json["data"]["inverses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["from"] == "FR-14" && r["field"] == "relates" && r["role"] == "constrained_by"));
}

#[test]
fn as_of_validation_and_source_expiry_block_check() {
    let project = TempProject::new("as-of");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();
    for args in [
        vec!["check", "--as-of", "2027-02-30", "--json"],
        vec!["check", "--as-of=2027-13-01", "--json"],
        vec!["get", "FR-14", "--as-of", "2027-1-1", "--json"],
        vec!["refs", "FR-14", "--as-of", "0000-01-01", "--json"],
        vec!["impact", "FR-14", "--as-of", "2027-04-31", "--json"],
        vec!["context", "FR-14", "--as-of", "abc", "--json"],
        vec!["trace", "--gaps", "--as-of", "2027-00-10", "--json"],
        vec!["sources", "--as-of", "2027-12-32", "--json"],
        vec![
            "apply",
            "--dry-run",
            "--ops",
            ops_arg.as_str(),
            "--as-of",
            "2027-02-29",
            "--json",
        ],
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 2, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false, "args={args:?}");
        assert_eq!(json["revision"], Value::Null);
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-USAGE"));
    }

    rewrite_doc(root, "sources/RFC-9110.dall", |t| {
        t.replace("2027-06-01", "2020-01-01")
    });
    let expired = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&expired), 1);
    let expired_json = parse_json(&expired);
    assert!(expired_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SOURCE-EXPIRED"));
    let explicit = run(root, &["check", "--as-of", "2019-12-31", "--json"]);
    assert_eq!(exit_code(&explicit), 0);
    assert_eq!(parse_json(&explicit)["ok"], true);
}

#[test]
fn read_commands_ignore_source_and_coverage_errors_but_block_broken_graph() {
    let project = TempProject::new("read-blocking");
    let root = project.path();
    rewrite_doc(root, "sources/RFC-9110.dall", |t| {
        t.replace("2027-06-01", "2020-01-01")
    });
    for args in [
        vec!["get", "FR-14", "--json"],
        vec!["refs", "FR-14", "--json"],
        vec!["impact", "FR-14", "--json"],
        vec!["context", "FR-14", "--json"],
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], true, "args={args:?}");
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-SOURCE-EXPIRED"));
    }
    write_doc(
        root,
        "obligations/OBL-1.dall",
        "use _std::docs::obligation\n\n_std::docs::obligation OBL-1 {\n  title: \"Obligation\"\n  status: active\n  statement: ```\nFulfill.\n```\n}\n",
    );
    let with_coverage = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(exit_code(&with_coverage), 0);
    let coverage_json = parse_json(&with_coverage);
    assert!(coverage_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"].as_str().unwrap().contains("COVERAGE")));

    rewrite_doc(root, "decisions/ADR.PRIV-2.dall", |t| {
        t.replace("@FR-14", "@NO-EXISTE")
    });
    for args in [
        vec!["get", "FR-14", "--json"],
        vec!["refs", "FR-14", "--json"],
        vec!["impact", "FR-14", "--json"],
        vec!["context", "FR-14", "--json"],
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 1, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false, "args={args:?}");
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-REF-NOT-FOUND"));
    }
    let trace = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(exit_code(&trace), 1);
    let sources = run(root, &["sources", "--json"]);
    assert_eq!(exit_code(&sources), 1);
}

#[test]
fn context_and_get_report_source_status_with_effective_as_of() {
    let project = TempProject::new("context-source");
    let root = project.path();
    rewrite_doc(root, "decisions/ADR.PRIV-2.dall", |t| {
        t.replace(
            "  relates: @FR-14 as relates_to\n",
            "  relates: @FR-14 as relates_to\n  source: @RFC-9110\n",
        )
    });
    let context = run(
        root,
        &["context", "ADR.PRIV-2", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&context), 0);
    let context_json = parse_json(&context);
    let text = context_json["data"]["text"].as_str().unwrap();
    assert!(text.contains("source RFC-9110: expired"), "{text}");
    let get = run(
        root,
        &["get", "ADR.PRIV-2", "--as-of", "2027-12-31", "--json"],
    );
    let get_json = parse_json(&get);
    assert!(get_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "expired"));
    let get_current = run(
        root,
        &["get", "ADR.PRIV-2", "--as-of", "2026-12-22", "--json"],
    );
    let current_json = parse_json(&get_current);
    assert!(current_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));
}

#[test]
fn sources_reports_five_states_with_exit_codes() {
    let current = TempProject::new("source-current");
    let out = run(current.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(
        json["data"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "RFC-9110")
            .unwrap()["status"],
        "current"
    );

    let expired = TempProject::new("source-expired");
    let out = run(
        expired.path(),
        &["sources", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SOURCE-EXPIRED"));

    let modified = TempProject::new("source-modified");
    fs::write(
        modified.path().join("assets/external/rfc9110.txt"),
        "alterado",
    )
    .unwrap();
    let out = run(modified.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 1);
    let json = parse_json(&out);
    assert!(json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "digest_changed"));

    let no_snapshot = TempProject::new("source-no-snapshot");
    rewrite_doc(no_snapshot.path(), "sources/RFC-9110.dall", |t| {
        t.replace("  snapshot: \"assets/external/rfc9110.txt\"\n", "")
    });
    let out = run(no_snapshot.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(json["ok"], true, "{json}");
    assert!(json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "no_snapshot"));
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "W-SOURCE-NO-SNAPSHOT"));

    let pending = TempProject::new("source-pending");
    rewrite_doc(pending.path(), "sources/RFC-9110.dall", |t| {
        t.replace("  version: \"RFC 9110\"\n", "")
    });
    let out = run(pending.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(json["ok"], true, "{json}");
    assert!(json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "pending"));
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "W-SOURCE-PENDING"));
}

#[test]
fn check_paths_scopes_summary_and_validates_paths() {
    let project = TempProject::new("check-paths");
    let root = project.path();
    let missing = run(root, &["check", "missing/path", "--json"]);
    assert_eq!(exit_code(&missing), 2);
    assert!(parse_json(&missing)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-USAGE"));
    let parent = run(root, &["check", "../outside", "--json"]);
    assert_eq!(exit_code(&parent), 2);

    fs::create_dir_all(root.join("z")).unwrap();
    write_doc(
        root,
        "z/Z.dall",
        "use _std::docs::class\n\n_std::docs::class ZCLASS {\n  title: \"Z\"\n}\n",
    );
    fs::create_dir_all(root.join("zz")).unwrap();
    write_doc(
        root,
        "zz/ZZ.dall",
        "use _std::docs::class\n\n_std::docs::class ZZCLASS {\n  title: \"ZZ\"\n  unknown_field: \"x\"\n}\n",
    );

    let scoped = run(root, &["check", "z", "--json"]);
    assert_eq!(exit_code(&scoped), 0);
    let scoped_json = parse_json(&scoped);
    assert_eq!(scoped_json["data"]["files"], 1);
    assert_eq!(scoped_json["data"]["nodes"], 1);
    assert!(scoped_json["diagnostics"].as_array().unwrap().is_empty());

    let zz = run(root, &["check", "zz", "--json"]);
    assert_eq!(exit_code(&zz), 1);
    let zz_json = parse_json(&zz);
    assert_eq!(zz_json["data"]["files"], 1);
    assert!(zz_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-FIELD-UNKNOWN"));

    let requirements = run(root, &["check", "requirements", "--json"]);
    assert_eq!(exit_code(&requirements), 0);
    let req_json = parse_json(&requirements);
    assert_eq!(req_json["data"]["files"], 1);
    assert_eq!(req_json["data"]["nodes"], 3);
    assert_eq!(req_json["data"]["typed_refs"], 2);

    rewrite_doc(root, "requirements/FR-14.dall", |t| {
        t.replace("priority: must", "priority: invalido")
    });
    let failing = run(root, &["check", "requirements", "--json"]);
    assert_eq!(exit_code(&failing), 1);
    let fail_json = parse_json(&failing);
    assert_eq!(fail_json["data"]["files"], 1);
    assert!(fail_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-ENUM" && d["file"] == "requirements/FR-14.dall"));
}

#[test]
fn help_and_version_json_envelopes_and_fmt_help() {
    let project = TempProject::new("help-json");
    let root = project.path();
    let help = run(root, &["--json", "--help"]);
    assert_eq!(exit_code(&help), 0);
    let help_json = parse_json(&help);
    assert_eq!(help_json["ok"], true);
    assert_eq!(help_json["revision"], Value::Null);
    let text = help_json["data"]["help"].as_str().unwrap();
    assert!(text.contains("dall"));
    assert!(text.contains("fmt"));

    for args in [vec!["--help"], vec!["-h"]] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "dall",
            "Usage:",
            "Commands:",
            "check",
            "get",
            "refs",
            "impact",
            "context",
            "trace",
            "sources",
            "schema",
            "fmt",
            "apply",
            "--root",
            "--json",
        ] {
            assert!(
                stdout.contains(expected),
                "missing {expected:?} in help:\n{stdout}"
            );
        }
        assert!(output.stderr.is_empty(), "args={args:?}");
    }
    for args in [vec!["--version"], vec!["-V"]] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "dall 0.1.0");
    }
    let version = run(root, &["--version", "--json"]);
    assert_eq!(parse_json(&version)["data"]["version"], "0.1");
}

#[test]
fn parse_and_domain_usage_errors_honor_json_and_exit_code() {
    let project = TempProject::new("usage-errors");
    let root = project.path();
    let json_cases: &[&[&str]] = &[
        &["--json", "--definitely-unknown"],
        &["bogus", "--json"],
        &["get", "--json"],
        &["context", "FR-14", "--max-bytes", "nope", "--json"],
        &["trace", "--json"],
        &["sources", "extra", "--json"],
        &["schema", "extra", "--json"],
        &["fmt", "--json"],
        &["fmt", "--check", "--write", "--json"],
        &["apply", "--json"],
        &["apply", "--dry-run", "--write", "--json"],
        &["check", "--as-of", "--json"],
    ];
    for args in json_cases {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 2, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false, "args={args:?}");
        assert_eq!(json["version"], "0.1", "args={args:?}");
        assert_eq!(json["revision"], Value::Null, "args={args:?}");
        assert_eq!(json["data"], Value::Null, "args={args:?}");
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["code"] == "E-USAGE"));
    }
    let missing_command = run(root, &[]);
    assert_eq!(exit_code(&missing_command), 2);
    assert!(String::from_utf8_lossy(&missing_command.stderr).contains("missing command"));
    let fmt_missing_mode = run(root, &["fmt"]);
    assert_eq!(exit_code(&fmt_missing_mode), 2);
    assert!(String::from_utf8_lossy(&fmt_missing_mode.stderr)
        .contains("fmt requires exactly one of --check or --write"));
    let apply_missing_mode = run(root, &["apply"]);
    assert_eq!(exit_code(&apply_missing_mode), 2);
    assert!(String::from_utf8_lossy(&apply_missing_mode.stderr)
        .contains("apply requires exactly one of --dry-run or --write"));
}

#[test]
fn global_root_json_and_equals_forms_work_before_or_after_subcommand() {
    let project = TempProject::new("global-options");
    let root = project.path();
    let root_arg = root.to_string_lossy().into_owned();
    let root_equals = format!("--root={root_arg}");
    let cases: &[&[&str]] = &[
        &["--json", "schema"],
        &["schema", "--json"],
        &["--root", &root_arg, "schema", "--json"],
        &["schema", "--json", "--root", &root_arg],
        &[&root_equals, "check", "--json"],
        &["check", "--as-of=2019-12-31", "--json"],
        &[
            "check",
            "--as-of",
            "2019-12-31",
            "--root",
            &root_arg,
            "--json",
        ],
        &["context", "FR-14", "--max-bytes", "200", "--json"],
        &["context", "FR-14", "--max-bytes=200", "--json"],
        &["--json", "get", "FR-14"],
        &["fmt", "--check", "--json", "--root", &root_arg],
    ];
    for args in cases {
        let output = run(root, args);
        assert_eq!(
            exit_code(&output),
            0,
            "args={args:?}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let json = parse_json(&output);
        assert_eq!(json["ok"], true, "args={args:?}");
    }
}

#[test]
fn load_errors_exit_with_usage_io_code() {
    let project = TempProject::new("load-exit");
    let root = project.path();
    fs::remove_file(root.join("documentall.toml")).unwrap();
    for args in [
        vec!["check", "--json"],
        vec!["get", "FR-14", "--json"],
        vec!["sources", "--json"],
        vec!["schema", "--json"],
        vec!["fmt", "--check", "--json"],
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 2, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false);
        assert_eq!(json["revision"], Value::Null);
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-PROFILE-MISSING"));
    }
}

#[test]
fn revision_and_expect_revision_guard_apply() {
    let project = TempProject::new("revision");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();
    let check = run(root, &["check", "--json"]);
    let check_json = parse_json(&check);
    let revision = check_json["revision"].as_str().unwrap().to_string();
    assert!(revision.starts_with("sha256:"));
    assert_eq!(check_json["data"]["ok"], true);

    let set_ops = json!({
        "ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]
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
    let flagged_json = parse_json(&flagged);
    assert_eq!(flagged_json["revision"], revision);
    let new_check = parse_json(&run(root, &["check", "--json"]));
    assert_ne!(new_check["revision"], revision);
}

#[test]
fn apply_rejects_unknown_ops_invalid_batches_and_old_ops() {
    let project = TempProject::new("apply-invalid");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    let fr_original = fs::read(&fr_path).unwrap();
    let adr_original = fs::read(&adr_path).unwrap();

    let unknown_variant_field = write_ops(
        root,
        "unknown-field.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}, "desconocido": true}]}),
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
        json!({"ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]}),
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
            {"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR.PRIV-2", "field": "missing_field", "value": {"kind": "string", "text": "x"}}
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
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "string", "text": "should", "value": "x"}}]}),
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
    let project = TempProject::new("apply-atomic");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    fs::set_permissions(&fr_path, fs::Permissions::from_mode(0o600)).unwrap();
    let ops = write_ops(
        root,
        "multi.json",
        json!({"ops": [
            {"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR.PRIV-2", "field": "title", "value": {"kind": "string", "text": "Changed title"}}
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
        fs::read(demo_dir().join("requirements/FR-14.dall")).unwrap()
    );
    assert!(fs::read_to_string(&adr_path)
        .unwrap()
        .contains("Changed title"));

    // Non-canonical CRLF input is rewritten canonically to LF.
    let crlf_project = TempProject::new("apply-crlf");
    let crlf_root = crlf_project.path();
    let fr = crlf_root.join("requirements/FR-14.dall");
    let original = fs::read_to_string(&fr).unwrap();
    let crlf = original.replace('\n', "\r\n");
    fs::write(&fr, crlf.as_bytes()).unwrap();
    let ops = write_ops(
        crlf_root,
        "crlf.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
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
    let failure_project = TempProject::new("apply-fail");
    let fail_root = failure_project.path();
    let ops = write_ops(
        fail_root,
        "multi.json",
        json!({"ops": [
            {"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}},
            {"op": "set", "id": "ADR.PRIV-2", "field": "title", "value": {"kind": "string", "text": "Must not be written"}}
        ]}),
    );
    let fr = fail_root.join("requirements/FR-14.dall");
    let adr = fail_root.join("decisions/ADR.PRIV-2.dall");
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
    let project = TempProject::new("apply-large");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let mut big = String::from("use _std::docs::ac\nuse _std::docs::fr\n\n_std::docs::fr FR-14 {\n  title: \"Record informed consent\"\n  status: approved\n  priority: must\n  verification: test\n  statement: ```\n");
    for i in 0..25_000 {
        big.push_str(&format!("line {i}\n"));
    }
    big.push_str("```\n  derives_from: @BP.AD.PR-3\n  relates: @ADR.PRIV-2 as constrained_by\n\n  _std::docs::ac AC-FR-14-1 {\n    statement: \"Criterion one.\"\n  }\n\n  _std::docs::ac AC-FR-14-2 {\n    statement: \"Criterion two.\"\n  }\n}\n");
    fs::write(
        &fr_path,
        canonicalize_source("requirements/FR-14.dall", &big),
    )
    .unwrap();
    let ops = write_ops(
        root,
        "big-ops.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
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
fn apply_ops_path_is_confined_to_root() {
    let project = TempProject::new("ops-confine");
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
        r#"{"ops":[{"op":"set","id":"FR-14","field":"priority","value":{"kind":"bare","value":"should"}}]}"#,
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
    assert_eq!(exit_code(&absolute), 2);
    assert!(parse_json(&absolute)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-USAGE" || d["code"] == "E-IO"));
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
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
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
fn fmt_check_fails_on_noncanonical_and_write_fixes_it() {
    let project = TempProject::new("fmt");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let canonical = fs::read_to_string(&fr_path).unwrap();
    // Non-canonical but parse-equivalent: CRLF + extra blank line + no final newline.
    let noncanonical = canonical
        .replace('\n', "\r\n")
        .trim_end_matches("\r\n")
        .to_string();
    assert_ne!(noncanonical.as_bytes(), canonical.as_bytes());
    fs::write(&fr_path, noncanonical.as_bytes()).unwrap();

    let check = run(root, &["fmt", "--check", "--json"]);
    assert_eq!(
        exit_code(&check),
        1,
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    let check_json = parse_json(&check);
    assert_eq!(check_json["ok"], false);
    assert_eq!(check_json["data"]["mode"], "check");
    assert_eq!(
        check_json["data"]["changed_files"],
        json!(["requirements/FR-14.dall"])
    );
    assert!(check_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-FMT-NONCANONICAL" && d["file"] == "requirements/FR-14.dall"));
    assert_eq!(
        fs::read(&fr_path).unwrap(),
        noncanonical.as_bytes(),
        "--check never writes"
    );

    let write = run(root, &["fmt", "--write", "--json"]);
    assert_eq!(
        exit_code(&write),
        0,
        "{}",
        String::from_utf8_lossy(&write.stdout)
    );
    let write_json = parse_json(&write);
    assert_eq!(write_json["ok"], true);
    assert_eq!(write_json["data"]["mode"], "write");
    assert_eq!(write_json["data"]["written"], true);
    assert_eq!(
        write_json["data"]["changed_files"],
        json!(["requirements/FR-14.dall"])
    );
    assert!(!write_json["data"]["diff"].as_str().unwrap().is_empty());
    assert_eq!(fs::read_to_string(&fr_path).unwrap(), canonical);

    let clean = run(root, &["fmt", "--check", "--json"]);
    assert_eq!(exit_code(&clean), 0);
    let clean_json = parse_json(&clean);
    assert_eq!(clean_json["ok"], true);
    assert_eq!(clean_json["data"]["changed_files"], json!([]));

    // Definition files are included and canonicalized without adding reserved fields.
    let project_file = root.join("types/demo.dall");
    let canonical_profile = fs::read_to_string(&project_file).unwrap();
    fs::write(&project_file, canonical_profile.replace('\n', "\r\n")).unwrap();
    let check = run(root, &["fmt", "--check", "--json"]);
    assert_eq!(exit_code(&check), 1);
    assert!(parse_json(&check)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-FMT-NONCANONICAL" && d["file"] == "types/demo.dall"));
    let write = run(root, &["fmt", "--write", "--json"]);
    assert_eq!(exit_code(&write), 0);
    let fixed_profile = fs::read_to_string(&project_file).unwrap();
    assert_eq!(fixed_profile, canonical_profile);
    assert!(!fixed_profile.contains("_nid"));
    assert!(!fixed_profile.contains("_hash"));

    // fmt validates hashes before writing.
    let invalid_path = root.join("requirements/FR-14.dall");
    let good = fs::read_to_string(&invalid_path).unwrap();
    let bad: String = good
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("_hash: h1_") {
                "  _hash: h1_00000000000000000000000000000000".to_string()
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(&invalid_path, &bad).unwrap();
    let out = run(root, &["fmt", "--write", "--json"]);
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-HASH-MISMATCH"));
    assert_eq!(fs::read_to_string(&invalid_path).unwrap(), bad);
}

#[test]
fn commands_are_byte_deterministic() {
    let project = TempProject::new("determinism");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();
    let cases: Vec<Vec<&str>> = vec![
        vec!["refs", "FR-14", "--json"],
        vec!["impact", "PACIENTE", "--json"],
        vec!["context", "FR-14", "--max-bytes", "600", "--json"],
        vec!["trace", "--gaps", "--json"],
        vec!["sources", "--json"],
        vec!["schema", "--json"],
        vec!["fmt", "--check", "--json"],
        vec!["apply", "--dry-run", "--ops", ops_arg.as_str(), "--json"],
    ];
    for args in cases {
        let first = run(root, &args);
        let second = run(root, &args);
        assert_eq!(exit_code(&first), 0, "args={args:?}");
        assert_eq!(first.stdout, second.stdout, "args={args:?}");
        let json = parse_json(&first);
        assert!(
            json["revision"].as_str().unwrap().starts_with("sha256:"),
            "args={args:?}"
        );
    }
}

#[test]
fn get_refs_impact_apply_hash_and_identity_change() {
    let project = TempProject::new("enrich");
    let root = project.path();
    rewrite_doc(root, "decisions/ADR.PRIV-2.dall", |t| {
        t.replace(
            "  relates: @FR-14 as relates_to\n",
            "  relates: @FR-14 as relates_to\n  source: @RFC-9110\n",
        )
    });
    rewrite_doc(root, "diagrams/PACIENTE.dall", |t| {
        t.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14.",
        )
    });
    let get_adr = parse_json(&run(
        root,
        &["get", "ADR.PRIV-2", "--as-of", "2026-12-22", "--json"],
    ));
    assert!(get_adr["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));
    let refs_adr = parse_json(&run(
        root,
        &["refs", "ADR.PRIV-2", "--as-of", "2026-12-22", "--json"],
    ));
    assert!(refs_adr["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));
    let impact = run(root, &["impact", "FR-14", "--json"]);
    let impact_json = parse_json(&impact);
    let deps = impact_json["data"]["dependents"].as_array().unwrap();
    let adr_dep = deps.iter().find(|d| d["id"] == "ADR.PRIV-2").unwrap();
    assert_eq!(adr_dep["via_field"], "relates");
    assert_eq!(adr_dep["via_role"], "relates_to");
    assert_eq!(adr_dep["mention"], false);
    let mention = deps.iter().find(|d| d["id"] == "PACIENTE").unwrap();
    assert_eq!(mention["mention"], true);

    let before = parse_json(&run(root, &["get", "FR-14", "--json"]));
    let nid_before = before["data"]["node"]["nid"].as_str().unwrap().to_string();
    let hash_before = before["data"]["node"]["hash"].as_str().unwrap().to_string();
    let ops = write_ops(
        root,
        "hash-ops.json",
        json!({"ops": [{"op": "set", "id": "FR-14", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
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
        .find(|d| d["id"] == "ADR.PRIV-2")
        .unwrap();
    assert_eq!(applied_dep["via_field"], "relates");
    assert_eq!(applied_dep["via_role"], "relates_to");
    let after = parse_json(&run(root, &["get", "FR-14", "--json"]));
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
    let project = TempProject::new("reserved-ops");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();
    let cases = [
        (
            json!({"ops": [{"op": "set", "id": "FR-14", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "add", "id": "FR-14", "field": "_nid", "value": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "remove", "id": "FR-14", "field": "_nid"}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "set", "id": "FR-14", "field": "_hash", "value": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}]}),
            "E-RESERVED-FIELD",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_nid": {"kind": "bare", "value": "n_00000000000000000000000000000000"}}}]}),
            "E-NID-IMMUTABLE",
        ),
        (
            json!({"ops": [{"op": "create", "parent": "FR-14", "type": "_std::docs::ac", "id": "AC-X", "fields": {"_hash": {"kind": "bare", "value": "h1_00000000000000000000000000000000"}}}]}),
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
    let project = TempProject::new("apply-delete");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    let rfc_path = root.join("sources/RFC-9110.dall");
    let fr_original = fs::read(&fr_path).unwrap();
    let adr_original = fs::read(&adr_path).unwrap();

    // Dry-run of a child deletion previews the diff without writing.
    let del_child = write_ops(
        root,
        "del-child.json",
        json!({"ops": [{"op": "delete", "id": "AC-FR-14-2"}]}),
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
        "requirements/FR-14.dall"
    );
    let diff = dry_json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("-  _std::docs::ac AC-FR-14-2 {"), "{diff}");
    assert!(diff.contains("AC-FR-14-2") && !diff.contains("+  _std::docs::ac"));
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
    assert!(!after_child.contains("AC-FR-14-2"));
    assert!(after_child.contains("AC-FR-14-1"));
    assert!(after_child.contains("bank::fr FR-14") || after_child.contains("_std::docs::fr FR-14"));
    assert_eq!(exit_code(&run(root, &["check", "--json"])), 0);

    // Deleting a referenced node is rejected without writing anything.
    let before_ref_delete = fs::read(&fr_path).unwrap();
    let del_ref = write_ops(
        root,
        "del-ref.json",
        json!({"ops": [{"op": "delete", "id": "FR-14"}]}),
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
            {"op": "remove", "id": "ADR.PRIV-2", "field": "relates"},
            {"op": "delete", "id": "FR-14"}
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
        vec!["decisions/ADR.PRIV-2.dall", "requirements/FR-14.dall"]
    );
    let root_diff = done["data"]["diff"].as_str().unwrap();
    assert!(root_diff.contains("-_std::docs::fr FR-14 {"), "{root_diff}");
    assert!(root_diff.contains("-  _std::docs::ac AC-FR-14-1 {"));
    assert!(!fr_path.exists());
    assert!(!fs::read_to_string(&adr_path)
        .unwrap()
        .contains("relates: @FR-14"));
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
    let project = TempProject::new("add-remove-field");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let add_owner = write_ops(
        root,
        "owner.json",
        json!({"ops": [{"op": "add", "id": "FR-14", "field": "owner", "value": {"kind": "string", "text": "team"}}]}),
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
        json!({"ops": [{"op": "remove", "id": "FR-14", "field": "owner", "value": {"kind": "string", "text": "other"}}]}),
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
        json!({"ops": [{"op": "remove", "id": "FR-14", "field": "owner"}]}),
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
