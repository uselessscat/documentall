use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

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
    Command::new(env!("CARGO_BIN_EXE_documentall"))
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

    let first = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(exit_code(&first), 0);
    let first_json = parse_json(&first);
    assert_eq!(first_json["ok"], true);
    let node = &first_json["data"]["node"];
    assert_eq!(node["id"], "FR-14");
    assert_eq!(node["kind"], "fr");
    assert!(node["nid"].as_str().unwrap().starts_with("nid_"));
    assert!(node["hash"].as_str().unwrap().starts_with("sha256:"));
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

    // Add a free mention in a string value to check mentions extraction.
    let patient = root.join("diagrams/PACIENTE.dall");
    let text = fs::read_to_string(&patient).unwrap();
    fs::write(
        &patient,
        text.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14 without a typed link.",
        ),
    )
    .unwrap();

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
    // Mentions are unique by (node, field, target).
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
    assert_eq!(association["kind"], "association");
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

    fs::create_dir_all(root.join("obligations")).unwrap();
    fs::write(
        root.join("obligations/OBL-1.dall"),
        "obligation OBL-1 {\n  title: \"Test obligation\"\n  status: active\n  statement: ```\nIt must be fulfilled.\n```\n}\n",
    )
    .unwrap();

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
    assert!(gapped_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"].as_str().unwrap().contains("COVERAGE")));

    fs::write(
        root.join("requirements/FR-OBL.dall"),
        "fr FR-OBL {\n  title: \"Fulfill obligation\"\n  status: draft\n  statement: ```\nFulfills obligation OBL-1.\n```\n  relates: @OBL-1 as satisfies\n\n  ac AC-FR-OBL-1 {\n    statement: \"The obligation is fulfilled.\"\n  }\n}\n",
    )
    .unwrap();

    let resolved = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(exit_code(&resolved), 0);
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
    assert_eq!(json["ok"], true);
    let source = json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "RFC-9110")
        .unwrap();
    assert_eq!(source["status"], "current");
    assert_eq!(source["kind"], "source");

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
    assert_eq!(modified_json["ok"], false);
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
fn apply_dry_run_write_and_rejections() {
    let project = TempProject::new("apply");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();

    let set_ops = write_ops(
        root,
        "set.json",
        serde_json::json!({
            "ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]
        }),
    );
    let set_arg = set_ops.to_string_lossy().into_owned();

    let dry = run(root, &["apply", "--dry-run", "--ops", &set_arg, "--json"]);
    assert_eq!(exit_code(&dry), 0);
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["ok"], true);
    assert_eq!(dry_json["data"]["dry_run"], true);
    assert_eq!(
        dry_json["data"]["changed_files"][0],
        "requirements/FR-14.dall"
    );
    let impact = dry_json["data"]["impact"].as_array().unwrap();
    let dep = impact.iter().find(|d| d["id"] == "ADR.PRIV-2").unwrap();
    assert_eq!(dep["kind"], "adr");
    assert_eq!(dep["distance"], 1);
    assert_eq!(dep["via_field"], "relates");
    assert_eq!(dep["via_role"], "relates_to");
    let diff = dry_json["data"]["diff"].as_str().unwrap();
    assert!(diff.contains("--- a/requirements/FR-14.dall"));
    assert!(diff.contains("+++ b/requirements/FR-14.dall"));
    assert!(diff.contains("-  priority: must"));
    assert!(diff.contains("+  priority: should"));
    assert_eq!(
        fs::read(&fr_path).unwrap(),
        original,
        "dry-run must not write"
    );

    let write = run(root, &["apply", "--write", "--ops", &set_arg, "--json"]);
    assert_eq!(exit_code(&write), 0);
    let write_json = parse_json(&write);
    assert_eq!(write_json["data"]["dry_run"], false);
    let updated = fs::read(&fr_path).unwrap();
    assert_ne!(updated, original);
    let old_lines: Vec<&str> = std::str::from_utf8(&original).unwrap().lines().collect();
    let new_lines: Vec<&str> = std::str::from_utf8(&updated).unwrap().lines().collect();
    assert_eq!(old_lines.len(), new_lines.len());
    let changed: Vec<usize> = old_lines
        .iter()
        .zip(new_lines.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(changed.len(), 1, "only the priority line changes");
    assert_eq!(new_lines[changed[0]], "  priority: should");
    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 0);

    // Invalid add_ref to a missing target: rejected and file untouched.
    let before_invalid = fs::read(&fr_path).unwrap();
    let bad_ops = write_ops(
        root,
        "bad.json",
        serde_json::json!({
            "ops": [{"op": "add_ref", "id": "FR-14", "field": "relates", "target": "NO-EXISTE", "role": "satisfies"}]
        }),
    );
    let bad_arg = bad_ops.to_string_lossy().into_owned();
    let bad = run(root, &["apply", "--write", "--ops", &bad_arg, "--json"]);
    assert_eq!(exit_code(&bad), 1);
    let bad_json = parse_json(&bad);
    assert_eq!(bad_json["ok"], false);
    assert!(!bad_json["diagnostics"].as_array().unwrap().is_empty());
    assert_eq!(fs::read(&fr_path).unwrap(), before_invalid);

    // Add a draft obligation so add_ref/remove_ref can both pass validation.
    fs::create_dir_all(root.join("obligations")).unwrap();
    fs::write(
        root.join("obligations/OBL-1.dall"),
        "obligation OBL-1 {\n  title: \"Test obligation\"\n  status: draft\n  statement: ```\nTest obligation.\n```\n}\n",
    )
    .unwrap();

    let add_ref_ops = write_ops(
        root,
        "add_ref.json",
        serde_json::json!({
            "ops": [{"op": "add_ref", "id": "FR-14", "field": "relates", "target": "OBL-1", "role": "satisfies"}]
        }),
    );
    let add_ref_arg = add_ref_ops.to_string_lossy().into_owned();
    let added = run(root, &["apply", "--write", "--ops", &add_ref_arg, "--json"]);
    assert_eq!(exit_code(&added), 0);
    let added_text = fs::read_to_string(&fr_path).unwrap();
    assert!(added_text.contains("relates: @OBL-1 as satisfies"));

    let remove_ref_ops = write_ops(
        root,
        "remove_ref.json",
        serde_json::json!({
            "ops": [{"op": "remove_ref", "id": "FR-14", "field": "relates", "target": "OBL-1", "role": "satisfies"}]
        }),
    );
    let remove_ref_arg = remove_ref_ops.to_string_lossy().into_owned();
    let removed = run(
        root,
        &["apply", "--write", "--ops", &remove_ref_arg, "--json"],
    );
    assert_eq!(exit_code(&removed), 0);
    let removed_text = fs::read_to_string(&fr_path).unwrap();
    assert!(!removed_text.contains("@OBL-1"));
    let check_removed = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check_removed), 0);

    let add_child_ops = write_ops(
        root,
        "add_child.json",
        serde_json::json!({
            "ops": [{
                "op": "add_child",
                "id": "FR-14",
                "child_text": "  ac AC-FR-14-3 {\n    statement: \"Additional criterion.\"\n  }\n"
            }]
        }),
    );
    let add_child_arg = add_child_ops.to_string_lossy().into_owned();
    let child_added = run(
        root,
        &["apply", "--write", "--ops", &add_child_arg, "--json"],
    );
    assert_eq!(exit_code(&child_added), 0);
    let check_child = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check_child), 0);
    let get = run(root, &["get", "FR-14", "--json"]);
    let get_json = parse_json(&get);
    let children: Vec<&str> = get_json["data"]["node"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(children.contains(&"AC-FR-14-3"));
}

#[test]
fn schema_json_is_pure_json_with_types_roles_and_coverage() {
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
    assert_eq!(data["use_std"], true);
    assert!(data["types"].get("fr").is_some());
    assert!(data["types"].get("source").is_some());
    assert!(data["types"].get("diagram").is_some());
    let relates = &data["types"]["fr"]["fields"]["relates"];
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
    assert!(targets.contains(&"obligation"));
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
        assert!(!json["diagnostics"].as_array().unwrap().is_empty());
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
    let patient = root.join("diagrams/PACIENTE.dall");
    let text = fs::read_to_string(&patient).unwrap();
    fs::write(
        &patient,
        text.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14. and also @ADR.PRIV-2.",
        ),
    )
    .unwrap();

    let rfc = run(root, &["refs", "RFC-9110", "--json"]);
    assert_eq!(exit_code(&rfc), 0);
    let rfc_json = parse_json(&rfc);
    assert!(rfc_json["data"]["mentions"].as_array().unwrap().is_empty());
    let sources = rfc_json["data"]["sources"].as_array().unwrap();
    assert!(sources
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
    let mentions = adr_json["data"]["mentions"].as_array().unwrap();
    assert!(mentions.iter().any(|m| {
        m["node"] == "PACIENTE" && m["field"] == "statement" && m["target"] == "ADR.PRIV-2"
    }));
    assert!(adr_json["data"]["inverses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| {
            r["from"] == "FR-14" && r["field"] == "relates" && r["role"] == "constrained_by"
        }));
}

#[test]
fn as_of_validation_and_default_today_detect_expiry() {
    let project = TempProject::new("as-of");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        serde_json::json!({"ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]}),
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
        assert!(
            json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "E-USAGE"),
            "args={args:?}"
        );
    }

    let source = root.join("sources/RFC-9110.dall");
    let text = fs::read_to_string(&source).unwrap();
    fs::write(&source, text.replace("2027-06-01", "2020-01-01")).unwrap();

    let expired = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&expired), 1);
    let expired_json = parse_json(&expired);
    assert_eq!(expired_json["ok"], false);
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
    let source = root.join("sources/RFC-9110.dall");
    let text = fs::read_to_string(&source).unwrap();
    fs::write(&source, text.replace("2027-06-01", "2020-01-01")).unwrap();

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

    fs::create_dir_all(root.join("obligations")).unwrap();
    fs::write(
        root.join("obligations/OBL-1.dall"),
        "obligation OBL-1 {\n  title: \"Obligation\"\n  status: active\n  statement: ```\nFulfill.\n```\n}\n",
    )
    .unwrap();
    let with_coverage = run(root, &["get", "FR-14", "--json"]);
    assert_eq!(exit_code(&with_coverage), 0);
    let coverage_json = parse_json(&with_coverage);
    assert_eq!(coverage_json["ok"], true);
    assert!(coverage_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"].as_str().unwrap().contains("COVERAGE")));

    let adr = root.join("decisions/ADR.PRIV-2.dall");
    let adr_text = fs::read_to_string(&adr).unwrap();
    fs::write(&adr, adr_text.replace("@FR-14", "@NO-EXISTE")).unwrap();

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
        assert!(
            json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "E-REF-NOT-FOUND"),
            "args={args:?}"
        );
    }
    let trace = run(root, &["trace", "--gaps", "--json"]);
    assert_eq!(exit_code(&trace), 1);
    let trace_json = parse_json(&trace);
    assert_eq!(trace_json["ok"], false);
    assert!(trace_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-REF-NOT-FOUND"));

    let sources = run(root, &["sources", "--json"]);
    assert_eq!(exit_code(&sources), 1);
    let sources_json = parse_json(&sources);
    assert_eq!(sources_json["ok"], false);
    assert!(sources_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-REF-NOT-FOUND"));
}

#[test]
fn context_and_get_report_source_status_with_effective_as_of() {
    let project = TempProject::new("context-source");
    let root = project.path();
    let adr = root.join("decisions/ADR.PRIV-2.dall");
    let text = fs::read_to_string(&adr).unwrap();
    fs::write(
        &adr,
        text.replace(
            "  relates: @FR-14 as relates_to\n}",
            "  relates: @FR-14 as relates_to\n  source: @RFC-9110\n}",
        ),
    )
    .unwrap();

    let context = run(
        root,
        &["context", "ADR.PRIV-2", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&context), 0);
    let context_json = parse_json(&context);
    assert_eq!(context_json["ok"], true);
    let text = context_json["data"]["text"].as_str().unwrap();
    assert!(text.contains("source RFC-9110: expired"), "{text}");

    let get = run(
        root,
        &["get", "ADR.PRIV-2", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&get), 0);
    let get_json = parse_json(&get);
    assert_eq!(get_json["ok"], true);
    let sources = get_json["data"]["sources"].as_array().unwrap();
    assert!(sources
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "expired"));

    let get_current = run(
        root,
        &["get", "ADR.PRIV-2", "--as-of", "2026-12-22", "--json"],
    );
    assert_eq!(exit_code(&get_current), 0);
    let current_json = parse_json(&get_current);
    assert!(current_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));

    let self_source = run(
        root,
        &["get", "RFC-9110", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&self_source), 0);
    let self_json = parse_json(&self_source);
    assert!(self_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "expired"));

    let refs = run(
        root,
        &["refs", "ADR.PRIV-2", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&refs), 0);
    let refs_json = parse_json(&refs);
    assert!(refs_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "expired"));
}

#[test]
fn sources_reports_five_states_with_exit_codes() {
    // current
    let current = TempProject::new("source-current");
    let out = run(current.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(json["ok"], true);
    let source = json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "RFC-9110")
        .unwrap();
    assert_eq!(source["status"], "current");

    // expired
    let expired = TempProject::new("source-expired");
    let out = run(
        expired.path(),
        &["sources", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&out), 1);
    let json = parse_json(&out);
    assert_eq!(json["ok"], false);
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-SOURCE-EXPIRED"));

    // digest_changed
    let modified = TempProject::new("source-modified");
    fs::write(
        modified.path().join("assets/external/rfc9110.txt"),
        "alterado",
    )
    .unwrap();
    let out = run(modified.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 1);
    assert_eq!(parse_json(&out)["ok"], false);
    let json = parse_json(&out);
    assert!(json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "digest_changed"));

    // no_snapshot
    let no_snapshot = TempProject::new("source-no-snapshot");
    let path = no_snapshot.path().join("sources/RFC-9110.dall");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("  snapshot: \"assets/external/rfc9110.txt\"\n", ""),
    )
    .unwrap();
    let out = run(no_snapshot.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(json["ok"], true);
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

    // pending
    let pending = TempProject::new("source-pending");
    let path = pending.path().join("sources/RFC-9110.dall");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("  version: \"RFC 9110\"\n", "")).unwrap();
    let out = run(pending.path(), &["sources", "--json"]);
    assert_eq!(exit_code(&out), 0);
    let json = parse_json(&out);
    assert_eq!(json["ok"], true);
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
    let json = parse_json(&missing);
    assert_eq!(json["ok"], false);
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-USAGE"));

    let parent = run(root, &["check", "../outside", "--json"]);
    assert_eq!(exit_code(&parent), 2);

    fs::create_dir_all(root.join("z")).unwrap();
    fs::write(root.join("z/Z.dall"), "class ZCLASS {\n  title: \"Z\"\n}\n").unwrap();
    fs::create_dir_all(root.join("zz")).unwrap();
    fs::write(
        root.join("zz/ZZ.dall"),
        "class ZZCLASS {\n  title: \"ZZ\"\n  unknown_field: \"x\"\n}\n",
    )
    .unwrap();

    let scoped = run(root, &["check", "z", "--json"]);
    assert_eq!(exit_code(&scoped), 0);
    let scoped_json = parse_json(&scoped);
    assert_eq!(scoped_json["ok"], true);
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
    assert_eq!(req_json["ok"], true);
    assert_eq!(req_json["data"]["files"], 1);
    assert_eq!(req_json["data"]["nodes"], 3);
    assert_eq!(req_json["data"]["typed_refs"], 2);
    assert!(req_json["diagnostics"].as_array().unwrap().is_empty());

    let fr = root.join("requirements/FR-14.dall");
    let text = fs::read_to_string(&fr).unwrap();
    fs::write(&fr, text.replace("priority: must", "priority: invalido")).unwrap();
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
fn help_and_version_json_envelopes() {
    let project = TempProject::new("help-json");
    let root = project.path();

    let help = run(root, &["--json", "--help"]);
    assert_eq!(exit_code(&help), 0);
    let help_json = parse_json(&help);
    assert_eq!(help_json["ok"], true);
    assert_eq!(help_json["revision"], Value::Null);
    assert!(help_json["data"]["help"]
        .as_str()
        .unwrap()
        .contains("documentall"));

    let version = run(root, &["--version", "--json"]);
    assert_eq!(exit_code(&version), 0);
    let version_json = parse_json(&version);
    assert_eq!(version_json["ok"], true);
    assert_eq!(version_json["revision"], Value::Null);
    assert_eq!(version_json["data"]["version"], "0.1");
}

#[test]
fn help_and_version_work_human_and_json_in_any_order() {
    let project = TempProject::new("help-version-order");
    let root = project.path();

    for args in [vec!["--help"], vec!["-h"]] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "documentall",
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
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "documentall 0.1.0"
        );
        assert!(output.stderr.is_empty(), "args={args:?}");
    }

    let help_cases: &[&[&str]] = &[
        &["--json", "--help"],
        &["--help", "--json"],
        &["-h", "--json"],
        &["--json", "-h"],
    ];
    for args in help_cases {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], true, "args={args:?}");
        assert_eq!(json["version"], "0.1", "args={args:?}");
        assert_eq!(json["revision"], Value::Null, "args={args:?}");
        let help = json["data"]["help"].as_str().unwrap();
        assert!(help.contains("documentall"), "args={args:?}");
        assert!(help.contains("Commands:"), "args={args:?}");
    }

    let version_cases: &[&[&str]] = &[
        &["--json", "--version"],
        &["--version", "--json"],
        &["-V", "--json"],
        &["get", "FR-14", "--version", "--json"],
    ];
    for args in version_cases {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 0, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], true, "args={args:?}");
        assert_eq!(json["revision"], Value::Null, "args={args:?}");
        assert_eq!(json["data"]["version"], "0.1", "args={args:?}");
    }
}

#[test]
fn parse_and_domain_usage_errors_honor_json_and_exit_code() {
    let project = TempProject::new("usage-errors");
    let root = project.path();

    let json_cases: &[&[&str]] = &[
        &["--json", "--definitely-unknown"],
        &["--definitely-unknown", "--json"],
        &["bogus", "--json"],
        &["--json", "bogus"],
        &["get", "--json"],
        &["context", "FR-14", "--max-bytes", "nope", "--json"],
        &["context", "FR-14", "--max-bytes=nope", "--json"],
        &["trace", "--json"],
        &["trace", "--gaps", "extra", "--json"],
        &["sources", "extra", "--json"],
        &["schema", "extra", "--json"],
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
        let diagnostics = json["diagnostics"].as_array().unwrap();
        assert!(
            diagnostics.iter().any(|d| d["code"] == "E-USAGE"),
            "args={args:?}"
        );
        assert!(
            diagnostics
                .iter()
                .all(|d| !d["message"].as_str().unwrap().is_empty()),
            "args={args:?}"
        );
    }

    let missing_command = run(root, &[]);
    assert_eq!(exit_code(&missing_command), 2);
    assert!(String::from_utf8_lossy(&missing_command.stderr).contains("missing command"));

    let unknown = run(root, &["--definitely-unknown"]);
    assert_eq!(exit_code(&unknown), 2);
    assert!(String::from_utf8_lossy(&unknown.stderr).starts_with("error:"));

    let trace_missing_gaps = run(root, &["trace"]);
    assert_eq!(exit_code(&trace_missing_gaps), 2);
    assert!(String::from_utf8_lossy(&trace_missing_gaps.stderr).contains("trace requires --gaps"));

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
        &["context", "FR-14", "--max-bytes=200", "--json"],
        &[
            "context",
            "FR-14",
            "--root",
            &root_arg,
            "--max-bytes=200",
            "--json",
        ],
        &["--json", "get", "FR-14"],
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
    ] {
        let output = run(root, &args);
        assert_eq!(exit_code(&output), 2, "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false);
        assert_eq!(json["revision"], Value::Null);
        assert!(
            json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "E-PROFILE-MISSING"),
            "args={args:?}"
        );
    }

    #[cfg(unix)]
    {
        let io_project = TempProject::new("load-io");
        let file = io_project.path().join("requirements/FR-14.dall");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let output = run(io_project.path(), &["check", "--json"]);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(exit_code(&output), 2);
        let json = parse_json(&output);
        assert_eq!(json["ok"], false);
        assert!(json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-IO"));
    }
}

#[test]
fn commands_are_byte_deterministic() {
    let project = TempProject::new("determinism");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        serde_json::json!({"ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();

    let cases: Vec<Vec<&str>> = vec![
        vec!["refs", "FR-14", "--json"],
        vec!["impact", "PACIENTE", "--json"],
        vec!["context", "FR-14", "--max-bytes", "600", "--json"],
        vec!["trace", "--gaps", "--json"],
        vec!["sources", "--json"],
        vec!["schema", "--json"],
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

    let set_ops = serde_json::json!({
        "ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]
    });
    let matching = write_ops(root, "matching.json", {
        let mut value = set_ops.clone();
        value["expect_revision"] = serde_json::json!(revision);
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
        value["expect_revision"] = serde_json::json!("sha256:deadbeef");
        value
    });
    let conflict_arg = conflict_ops.to_string_lossy().into_owned();
    let conflict = run(
        root,
        &["apply", "--write", "--ops", &conflict_arg, "--json"],
    );
    assert_eq!(exit_code(&conflict), 1);
    let conflict_json = parse_json(&conflict);
    assert_eq!(conflict_json["ok"], false);
    assert!(conflict_json["diagnostics"]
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
fn apply_rejects_unknown_ops_invalid_batches_and_invalid_fields() {
    let project = TempProject::new("apply-invalid");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    let fr_original = fs::read(&fr_path).unwrap();
    let adr_original = fs::read(&adr_path).unwrap();

    let unknown_variant_field = write_ops(
        root,
        "unknown-field.json",
        serde_json::json!({
            "ops": [{
                "op": "set_field",
                "id": "FR-14",
                "field": "priority",
                "value": "should",
                "desconocido": true
            }]
        }),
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
        serde_json::json!({
            "ops": [
                {"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"},
                {"op": "set_field", "id": "ADR.PRIV-2", "field": "missing_field", "value": "x"}
            ]
        }),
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

    let many_field = write_ops(
        root,
        "many.json",
        serde_json::json!({
            "ops": [{"op": "set_field", "id": "FR-14", "field": "relates", "value": "@ADR.PRIV-2 as constrained_by"}]
        }),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &many_field.to_string_lossy(),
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

    let missing_field = write_ops(
        root,
        "missing-field.json",
        serde_json::json!({
            "ops": [{"op": "set_field", "id": "FR-14", "field": "missing_field", "value": "x"}]
        }),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &missing_field.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), fr_original);

    let bad_child = write_ops(
        root,
        "bad-child.json",
        serde_json::json!({
            "ops": [{
                "op": "add_child",
                "id": "FR-14",
                "child_text": "  ac AC-FR-14-3 {\n    statement: \"unclosed\"\n"
            }]
        }),
    );
    let out = run(
        root,
        &[
            "apply",
            "--write",
            "--ops",
            &bad_child.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert_eq!(fs::read(&fr_path).unwrap(), fr_original);

    let ambiguous = TempProject::new("apply-ambiguous");
    let ambiguous_root = ambiguous.path();
    let ambiguous_fr = ambiguous_root.join("requirements/FR-14.dall");
    let text = fs::read_to_string(&ambiguous_fr).unwrap();
    let twice = text.replace(
        "  relates: @ADR.PRIV-2 as constrained_by\n",
        "  relates: @ADR.PRIV-2 as constrained_by\n  relates: @ADR.PRIV-2 as constrained_by\n",
    );
    fs::write(&ambiguous_fr, &twice).unwrap();
    let remove_ops = write_ops(
        ambiguous_root,
        "remove.json",
        serde_json::json!({
            "ops": [{
                "op": "remove_ref",
                "id": "FR-14",
                "field": "relates",
                "target": "ADR.PRIV-2",
                "role": "constrained_by"
            }]
        }),
    );
    let out = run(
        ambiguous_root,
        &[
            "apply",
            "--write",
            "--ops",
            &remove_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 1);
    assert!(parse_json(&out)["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-APPLY"));
    assert_eq!(fs::read_to_string(&ambiguous_fr).unwrap(), twice);
}

#[test]
fn apply_preserves_crlf_line_endings() {
    let project = TempProject::new("apply-crlf");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();
    let lf = String::from_utf8(original).unwrap();
    let crlf = lf.replace("\r\n", "\n").replace('\n', "\r\n");
    fs::write(&fr_path, crlf.as_bytes()).unwrap();

    let ops = write_ops(
        root,
        "crlf-ops.json",
        serde_json::json!({
            "ops": [
                {"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"},
                {"op": "set_field", "id": "FR-14", "field": "statement", "value": "Line one.\n\nLine two."},
                {"op": "add_field", "id": "FR-14", "field": "owner", "value": "team", "value_kind": "string"},
                {
                    "op": "add_child",
                    "id": "FR-14",
                    "child_text": "  ac AC-FR-14-3 {\n    statement: \"Additional criterion.\"\n  }\n"
                }
            ]
        }),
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
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let updated = fs::read(&fr_path).unwrap();
    for (idx, byte) in updated.iter().enumerate() {
        if *byte == b'\n' {
            assert!(
                idx > 0 && updated[idx - 1] == b'\r',
                "lone LF at byte {idx}"
            );
        }
    }
    let text = String::from_utf8(updated).unwrap();
    assert!(text.contains("  priority: should\r\n"));
    assert!(text.contains("  owner: \"team\"\r\n"));
    assert!(text.contains("  statement: ```\r\nLine one.\r\n\r\nLine two.\r\n```\r\n"));
    assert!(text.contains("AC-FR-14-3"));
    let check = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&check), 0);
}

#[cfg(unix)]
#[test]
fn apply_preserves_permissions_and_is_atomic_across_files() {
    let project = TempProject::new("apply-atomic");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let adr_path = root.join("decisions/ADR.PRIV-2.dall");
    fs::set_permissions(&fr_path, fs::Permissions::from_mode(0o600)).unwrap();
    let ops = write_ops(
        root,
        "multi.json",
        serde_json::json!({
            "ops": [
                {"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"},
                {"op": "set_field", "id": "ADR.PRIV-2", "field": "title", "value": "Changed title"}
            ]
        }),
    );
    let ops_arg = ops.to_string_lossy().into_owned();
    let out = run(root, &["apply", "--write", "--ops", &ops_arg, "--json"]);
    assert_eq!(exit_code(&out), 0);
    let mode = fs::metadata(&fr_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "permissions 600 preserved");
    assert_ne!(
        fs::read(&fr_path).unwrap(),
        fs::read(demo_dir().join("requirements/FR-14.dall")).unwrap()
    );
    assert!(fs::read_to_string(&adr_path)
        .unwrap()
        .contains("Changed title"));

    let failure_project = TempProject::new("apply-atomic-fail");
    let fail_root = failure_project.path();
    let fr = fail_root.join("requirements/FR-14.dall");
    let adr = fail_root.join("decisions/ADR.PRIV-2.dall");
    let fr_original = fs::read(&fr).unwrap();
    let adr_original = fs::read(&adr).unwrap();
    let fail_ops = write_ops(
        fail_root,
        "multi-fail.json",
        serde_json::json!({
            "ops": [
                {"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"},
                {"op": "set_field", "id": "ADR.PRIV-2", "field": "title", "value": "Must not be written"}
            ]
        }),
    );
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
            &fail_ops.to_string_lossy(),
            "--json",
        ],
    );
    fs::set_permissions(
        fail_root.join("decisions"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    assert_eq!(exit_code(&out), 2);
    let json = parse_json(&out);
    assert_eq!(json["ok"], false);
    assert!(json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-IO"));
    assert_eq!(fs::read(&fr).unwrap(), fr_original);
    assert_eq!(fs::read(&adr).unwrap(), adr_original);
    for directory in [fail_root.join("requirements"), fail_root.join("decisions")] {
        for entry in fs::read_dir(&directory).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "residual temp file: {name}");
            assert!(!name.contains(".bak."), "residual backup: {name}");
        }
    }

    let out = run(
        fail_root,
        &[
            "apply",
            "--write",
            "--ops",
            &fail_ops.to_string_lossy(),
            "--json",
        ],
    );
    assert_eq!(exit_code(&out), 0);
    assert_ne!(fs::read(&fr).unwrap(), fr_original);
    assert_ne!(fs::read(&adr).unwrap(), adr_original);
}

#[test]
fn apply_large_file_diff_is_fast() {
    let project = TempProject::new("apply-large");
    let root = project.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let mut big = String::new();
    big.push_str("fr FR-14 {\n  title: \"Record informed consent\"\n  status: approved\n  priority: must\n  verification: test\n  statement: ```\n");
    for i in 0..25_000 {
        big.push_str(&format!("line {i}\n"));
    }
    big.push_str("```\n  derives_from: @BP.AD.PR-3\n  relates: @ADR.PRIV-2 as constrained_by\n\n  ac AC-FR-14-1 {\n    statement: \"Criterion one.\"\n  }\n\n  ac AC-FR-14-2 {\n    statement: \"Criterion two.\"\n  }\n}\n");
    fs::write(&fr_path, &big).unwrap();
    let ops = write_ops(
        root,
        "big-ops.json",
        serde_json::json!({
            "ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]
        }),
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
        "stdout: {}",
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
        r#"{"ops":[{"op":"set_field","id":"FR-14","field":"priority","value":"should"}]}"#,
    )
    .unwrap();
    let outside_arg = outside.to_string_lossy().into_owned();
    let absolute = run(
        root,
        &["apply", "--dry-run", "--ops", &outside_arg, "--json"],
    );
    assert_eq!(exit_code(&absolute), 2);
    let abs_json = parse_json(&absolute);
    assert!(abs_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-USAGE" || d["code"] == "E-IO"));

    let relative_arg = format!("../{outside_name}");
    let relative = run(
        root,
        &["apply", "--dry-run", "--ops", &relative_arg, "--json"],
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
        serde_json::json!({"ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]}),
    );
    let inside_arg = inside.to_string_lossy().into_owned();
    let ok = run(
        root,
        &["apply", "--dry-run", "--ops", &inside_arg, "--json"],
    );
    assert_eq!(exit_code(&ok), 0);
    let _ = fs::remove_file(&outside);
}

#[test]
fn get_refs_sources_impact_mentions_and_apply_hash_change() {
    let project = TempProject::new("enrich");
    let root = project.path();
    let adr = root.join("decisions/ADR.PRIV-2.dall");
    let adr_text = fs::read_to_string(&adr).unwrap();
    fs::write(
        &adr,
        adr_text.replace(
            "  relates: @FR-14 as relates_to\n}",
            "  relates: @FR-14 as relates_to\n  source: @RFC-9110\n}",
        ),
    )
    .unwrap();
    let patient = root.join("diagrams/PACIENTE.dall");
    let patient_text = fs::read_to_string(&patient).unwrap();
    fs::write(
        &patient,
        patient_text.replace(
            "Person who starts a clinical care encounter.",
            "Person who mentions @FR-14.",
        ),
    )
    .unwrap();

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
    assert_eq!(exit_code(&impact), 0);
    let impact_json = parse_json(&impact);
    let deps = impact_json["data"]["dependents"].as_array().unwrap();
    let adr_dep = deps.iter().find(|d| d["id"] == "ADR.PRIV-2").unwrap();
    assert_eq!(adr_dep["via_field"], "relates");
    assert_eq!(adr_dep["via_role"], "relates_to");
    assert_eq!(adr_dep["mention"], false);
    let mention = deps.iter().find(|d| d["id"] == "PACIENTE").unwrap();
    assert_eq!(mention["distance"], 1);
    assert_eq!(mention["via_field"], "statement");
    assert!(mention["via_role"].is_null());
    assert_eq!(mention["mention"], true);

    let hash_before = parse_json(&run(root, &["get", "FR-14", "--json"]));
    let hash_before = hash_before["data"]["node"]["hash"]
        .as_str()
        .unwrap()
        .to_string();
    let ops = write_ops(
        root,
        "hash-ops.json",
        serde_json::json!({
            "ops": [{"op": "set_field", "id": "FR-14", "field": "priority", "value": "should"}]
        }),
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
    let apply_impact = apply_json["data"]["impact"].as_array().unwrap();
    let applied_dep = apply_impact
        .iter()
        .find(|d| d["id"] == "ADR.PRIV-2")
        .unwrap();
    assert_eq!(applied_dep["via_field"], "relates");
    assert_eq!(applied_dep["via_role"], "relates_to");
    let hash_after = parse_json(&run(root, &["get", "FR-14", "--json"]));
    let hash_after = hash_after["data"]["node"]["hash"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(hash_before, hash_after);
}
