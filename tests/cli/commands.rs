//! Read commands, `fmt`, envelopes and exit codes.

use crate::common::{exit_code, parse_json, TempDir};
use crate::support::*;
use std::fs;

use serde_json::{json, Value};

use documentall::identity::{is_valid_hash, is_valid_nid};

#[test]
fn check_and_get_json_demo_deterministic() {
    let project = TempDir::copy_of("demo");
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

    let first = run(root, &["get", "FR-07", "--json"]);
    assert_eq!(exit_code(&first), 0);
    let first_json = parse_json(&first);
    assert_eq!(first_json["ok"], true);
    let node = &first_json["data"]["node"];
    assert_eq!(node["id"], "FR-07");
    assert_eq!(node["kind"], "_std::docs::fr");
    let nid = node["nid"].as_str().unwrap();
    assert!(nid.starts_with("n_") && is_valid_nid(nid));
    let hash = node["hash"].as_str().unwrap();
    assert!(hash.starts_with("h1_") && is_valid_hash(hash));
    assert_eq!(node["local_hash"], node["hash"]);
    assert_eq!(node["file"], "requirements/FR-07.dall");
    assert!(node["span"]["end"].as_u64().unwrap() > 0);
    let children: Vec<&str> = node["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(children.contains(&"AC-LOAN-1"));
    assert!(children.contains(&"AC-LOAN-2"));
    let fields = node["fields"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .all(|f| f["key"] != "_nid" && f["key"] != "_hash"),
        "reserved fields are hidden from fields: {fields:?}"
    );
    let relates = fields.iter().find(|f| f["key"] == "relates").unwrap();
    assert_eq!(relates["value"], "@ADR-CARD-2 as constrained_by");
    assert_eq!(relates["value_kind"], "ref");
    assert!(relates["value_span"]["start"].as_u64().is_some());

    let second = run(root, &["get", "FR-07", "--json"]);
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    fs::write(
        root.join("requirements/FR-07.dall"),
        "fr FR-07 {\n  title: \"x\"\n  # broken\n}\n",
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

    let get = run(root, &["get", "FR-07", "--json"]);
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    rewrite_doc(root, "diagrams/MEMBER.dall", |text| {
        text.replace(
            "Person who borrows books from the library.",
            "Person who mentions @FR-07 without a typed link.",
        )
    });

    let output = run(root, &["refs", "FR-07", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    let data = &json["data"];
    let outgoing = data["outgoing"].as_array().unwrap();
    assert!(outgoing.iter().any(|r| {
        r["field"] == "derives_from" && r["target"] == "BOOK-LOAN" && r["role"].is_null()
    }));
    assert!(outgoing.iter().any(|r| {
        r["field"] == "relates" && r["target"] == "ADR-CARD-2" && r["role"] == "constrained_by"
    }));
    let incoming = data["incoming"].as_array().unwrap();
    assert!(incoming.iter().any(|r| {
        r["from"] == "ADR-CARD-2" && r["field"] == "relates" && r["role"] == "relates_to"
    }));
    assert_eq!(data["inverses"], data["incoming"]);
    let mentions = data["mentions"].as_array().unwrap();
    assert!(mentions
        .iter()
        .any(|m| { m["node"] == "MEMBER" && m["field"] == "statement" && m["target"] == "FR-07" }));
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let output = run(root, &["impact", "MEMBER", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    let dependents = json["data"]["dependents"].as_array().unwrap();
    let ids: Vec<&str> = dependents
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"MEMBER-CARD"), "{ids:?}");
    assert!(ids.contains(&"UML-LIBRARY"), "{ids:?}");
    assert!(!ids.contains(&"MEMBER"));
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
        .find(|d| d["id"] == "MEMBER-CARD")
        .unwrap();
    assert_eq!(association["kind"], "_std::docs::association");
    assert_eq!(association["distance"], 1);
    assert_eq!(association["via_field"], "from");
    assert!(association["via_role"].is_null());
    assert_eq!(association["mention"], false);
}

#[test]
fn context_respects_max_bytes_and_reports_omissions() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let small = run(root, &["context", "FR-07", "--max-bytes", "200", "--json"]);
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
        &["context", "FR-07", "--max-bytes", "100000", "--json"],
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
    assert!(text.contains("FR-07"));
    assert!(text.contains("field statement"));
    assert!(text.contains("AC-LOAN-1"));
}

#[test]
fn trace_gaps_detects_active_obligation_and_resolves_with_fr_ref() {
    let project = TempDir::copy_of("demo");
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
            && g["code"].as_str().unwrap().starts_with("E-CHECK-")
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
fn schema_json_is_pure_json_with_types_roles_checks_and_reserved() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let output = run(root, &["schema", "get", "--json"]);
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
        json!(["_nid", "_hash", "_ack", "_flag", "_test"])
    );
    assert_eq!(
        data["reserved_kinds"],
        json!(["_type", "_field", "_check"])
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
    assert_eq!(data["types"]["_std::docs::fr"]["checks"]["approved_has_ac"]["strategy"], "child");
}

#[test]
fn json_commands_always_emit_parseable_envelope_on_errors() {
    let project = TempDir::copy_of("demo");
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    rewrite_doc(root, "diagrams/MEMBER.dall", |text| {
        text.replace(
            "Person who borrows books from the library.",
            "Person who mentions @FR-07. and also @ADR-CARD-2.",
        )
    });
    let rfc = run(root, &["refs", "RFC-9110", "--json"]);
    assert_eq!(exit_code(&rfc), 0);
    let rfc_json = parse_json(&rfc);
    assert!(rfc_json["data"]["mentions"].as_array().unwrap().is_empty());

    let fr = run(root, &["refs", "FR-07", "--json"]);
    assert_eq!(exit_code(&fr), 0);
    let fr_json = parse_json(&fr);
    let mentions = fr_json["data"]["mentions"].as_array().unwrap();
    assert!(mentions
        .iter()
        .any(|m| { m["node"] == "MEMBER" && m["field"] == "statement" && m["target"] == "FR-07" }));
    assert!(!mentions.iter().any(|m| m["target"] == "FR-07."));
    assert!(!mentions.iter().any(|m| m["target"] == "ADR-CARD-2"));

    let adr = run(root, &["refs", "ADR-CARD-2", "--json"]);
    assert_eq!(exit_code(&adr), 0);
    let adr_json = parse_json(&adr);
    assert!(adr_json["data"]["mentions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["node"] == "MEMBER"
            && m["field"] == "statement"
            && m["target"] == "ADR-CARD-2"));
    assert!(adr_json["data"]["inverses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["from"] == "FR-07" && r["field"] == "relates" && r["role"] == "constrained_by"));
}

#[test]
fn read_commands_ignore_unmet_checks_but_block_broken_graph() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    write_doc(
        root,
        "obligations/OBL-1.dall",
        "use _std::docs::obligation\n\n_std::docs::obligation OBL-1 {\n  title: \"Obligation\"\n  status: active\n  statement: ```\nFulfill.\n```\n}\n",
    );
    let unfinished = run(root, &["get", "FR-07", "--json"]);
    assert_eq!(exit_code(&unfinished), 0);
    let of_a_check = |code: &str| code.starts_with("E-CHECK-");
    // It is of another node, so it only counts.
    let unfinished_json = parse_json(&unfinished);
    assert!(unfinished_json["diagnostics"].as_array().unwrap().is_empty(), "{unfinished_json}");
    let omitted = unfinished_json["omitted_diagnostics"].as_object().unwrap();
    assert!(omitted.keys().any(|code| of_a_check(code)), "{unfinished_json}");
    let own = parse_json(&run(root, &["get", "OBL-1", "--json"]));
    assert!(own["diagnostics"].as_array().unwrap().iter().any(|d| of_a_check(d["code"].as_str().unwrap())), "{own}");

    rewrite_doc(root, "decisions/ADR-CARD-2.dall", |t| {
        t.replace("@FR-07", "@NO-EXISTE")
    });
    for args in [
        vec!["get", "FR-07", "--json"],
        vec!["refs", "FR-07", "--json"],
        vec!["impact", "FR-07", "--json"],
        vec!["context", "FR-07", "--json"],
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
}

#[test]
fn check_paths_scopes_summary_and_validates_paths() {
    let project = TempDir::copy_of("demo");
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
    // Edited by hand: otherwise it would be its type that changed.
    project.write("zz/ZZ.dall", &project.read("zz/ZZ.dall").replace("\"x\"", "\"y\""));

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

    let edited = project.read("requirements/FR-07.dall").replace("priority: must", "priority: invalido");
    project.write("requirements/FR-07.dall", &edited);
    let failing = run(root, &["check", "requirements", "--json"]);
    assert_eq!(exit_code(&failing), 1);
    let fail_json = parse_json(&failing);
    assert_eq!(fail_json["data"]["files"], 1);
    assert!(fail_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-ENUM" && d["file"] == "requirements/FR-07.dall"));
}

#[test]
fn help_and_version_json_envelopes_and_fmt_help() {
    let project = TempDir::copy_of("demo");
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
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), concat!("dall ", env!("CARGO_PKG_VERSION")));
    }
    let version = run(root, &["--version", "--json"]);
    assert_eq!(parse_json(&version)["data"]["version"], "0.1");
}

#[test]
fn parse_and_domain_usage_errors_honor_json_and_exit_code() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let json_cases: &[&[&str]] = &[
        &["--json", "--definitely-unknown"],
        &["bogus", "--json"],
        &["get", "--json"],
        &["context", "FR-07", "--max-bytes", "nope", "--json"],
        &["trace", "--json"],
        &["schema", "extra", "--json"],
        &["schema", "--json"],
        &["fmt", "--json"],
        &["fmt", "--check", "--write", "--json"],
        &["apply", "--json"],
        &["apply", "--dry-run", "--write", "--json"],
        &["check", "--as-of=2026-01-01", "--json"],
        &["sources", "--json"],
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let root_arg = root.to_string_lossy().into_owned();
    let root_equals = format!("--root={root_arg}");
    let cases: &[&[&str]] = &[
        &["--json", "schema", "get"],
        &["schema", "get", "--json"],
        &["--root", &root_arg, "schema", "get", "--json"],
        &["schema", "get", "--json", "--root", &root_arg],
        &[&root_equals, "check", "--json"],
        &["context", "FR-07", "--max-bytes", "200", "--json"],
        &["context", "FR-07", "--max-bytes=200", "--json"],
        &["--json", "get", "FR-07"],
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    fs::remove_file(root.join("documentall.toml")).unwrap();
    for args in [
        vec!["check", "--json"],
        vec!["get", "FR-07", "--json"],
        vec!["schema", "get", "--json"],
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
fn fmt_check_fails_on_noncanonical_and_write_fixes_it() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let fr_path = root.join("requirements/FR-07.dall");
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
        json!(["requirements/FR-07.dall"])
    );
    assert!(check_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "E-FMT-NONCANONICAL" && d["file"] == "requirements/FR-07.dall"));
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
        json!(["requirements/FR-07.dall"])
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
    let invalid_path = root.join("requirements/FR-07.dall");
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
fn start_document_is_validated_and_exposed_in_schema_and_export() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    fs::write(
        root.join("documentall.toml"),
        "name = \"documentall-library\"\nstart = \"FR-07\"\n",
    )
    .unwrap();

    let schema = parse_json(&run(root, &["schema", "get", "--json"]));
    assert_eq!(schema["data"]["start"], "FR-07");
    let exported = crate::common::export(root);
    let profile = crate::common::records(&exported)
        .into_iter()
        .find(|record| record["record"] == "profile")
        .unwrap();
    assert_eq!(profile["start"], "FR-07");

    // A start document that does not exist is a configuration error.
    fs::write(
        root.join("documentall.toml"),
        "name = \"documentall-library\"\nstart = \"MISSING\"\n",
    )
    .unwrap();
    let output = run(root, &["check", "--json"]);
    assert_eq!(exit_code(&output), 1);
    let json = parse_json(&output);
    assert!(
        json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "E-PROFILE-INVALID" && d["file"] == "documentall.toml"),
        "{json}"
    );
    assert_eq!(exit_code(&run(root, &["get", "FR-07", "--json"])), 1);
}

#[test]
fn commands_are_byte_deterministic() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();
    let cases: Vec<Vec<&str>> = vec![
        vec!["refs", "FR-07", "--json"],
        vec!["impact", "MEMBER", "--json"],
        vec!["context", "FR-07", "--max-bytes", "600", "--json"],
        vec!["search", "card", "--match", "related", "--json"],
        vec!["trace", "--gaps", "--json"],
        vec!["schema", "get", "--json"],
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
fn context_and_its_list_of_omitted_parts_share_the_budget() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let size = |limit: usize| {
        let limit = limit.to_string();
        let json = parse_json(&run(root, &["context", "FR-07", "--max-bytes", &limit, "--json"]));
        let omitted: Vec<String> = json["data"]["omitted"]
            .as_array()
            .unwrap()
            .iter()
            .map(|label| label.as_str().unwrap().to_string())
            .collect();
        let text = json["data"]["text"].as_str().unwrap().len();
        assert_eq!(json["data"]["incomplete"], !omitted.is_empty());
        (text, omitted)
    };
    let (whole, omitted) = size(1_000_000);
    assert!(omitted.is_empty());
    assert_eq!(size(whole), (whole, Vec::new()));
    for limit in [0, 10, 100, 400, 600, whole - 1] {
        let (text, omitted) = size(limit);
        let last = omitted.last().unwrap();
        // Only the count of what is not even named goes beyond the limit.
        let count = if last.ends_with(" more") { last.len() } else { 0 };
        let used = text + omitted.join(", ").len() - count;
        assert!(used <= limit, "{used} bytes with a limit of {limit}");
    }
}

#[cfg(unix)]
#[test]
fn a_reader_that_stops_early_does_not_change_the_result() {
    let project = TempDir::copy_of("demo");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
        .args(["schema", "get", "--json"])
        .current_dir(project.path())
        .stdout(writer)
        .output()
        .unwrap();
    assert_eq!((output.status.code(), output.stderr), (Some(0), Vec::new()));
}

#[test]
fn fmt_write_returns_the_revision_that_results() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let file = "requirements/FR-07.dall";
    project.write(file, &project.read(file).replace("  priority:", "  priority:  "));
    let before = parse_json(&run(root, &["check", "--json"]));
    let written = parse_json(&run(root, &["fmt", "--write", "--json"]));
    assert_eq!(written["data"]["changed_files"][0], file);
    assert_ne!(written["revision"], before["revision"]);
    let after = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(written["revision"], after["revision"]);
}

#[test]
fn a_missing_start_document_is_reported_whatever_is_asked_for() {
    let project = TempDir::copy_of("library");
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\nstart = \"MISSING\"\n");
    for args in [&["check", "--json"][..], &["check", "requirements/FR-07.dall", "--json"], &["schema", "get", "--json"]] {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 1, "{args:?}");
        let found = parse_json(&output);
        let of_the_start = |item: &Value| {
            item["code"] == "E-PROFILE-INVALID" && item["message"].as_str().unwrap().contains("'MISSING'")
        };
        assert!(found["diagnostics"].as_array().unwrap().iter().any(of_the_start), "{args:?}: {found}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_utf_8_are_refused_with_a_diagnostic() {
    use std::os::unix::ffi::OsStrExt;
    let name = |bytes: &[u8]| std::ffi::OsStr::from_bytes(bytes).to_os_string();
    let project = TempDir::copy_of("library");
    let root = project.path();
    // Other files can have any name.
    std::fs::write(root.join(name(b"x\xFF.txt")), "").unwrap();
    assert_eq!(exit_code(&run(root, &["check"])), 0);

    let argument = std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
        .current_dir(root)
        .args([name(b"check"), name(b"x\xFF.dall"), name(b"--json")])
        .output()
        .unwrap();
    assert_eq!(exit_code(&argument), 2);
    assert_eq!(parse_json(&argument)["diagnostics"][0]["code"], "E-USAGE");

    for bytes in [b"x\xFE.dall", b"x\xFF.dall"] {
        std::fs::write(root.join(name(bytes)), "library::fr X {\n}\n").unwrap();
    }
    for args in [&["check", "--json"][..], &["get", "FR-07", "--json"]] {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 1, "{args:?}");
        let found = parse_json(&output);
        let found = found["diagnostics"].as_array().unwrap();
        assert_eq!(found.iter().filter(|item| item["code"] == "E-FILE-NAME").count(), 2, "{found:?}");
        assert!(found[0]["message"].as_str().unwrap().contains("x\\xFE.dall"), "{found:?}");
    }
}

#[test]
fn impact_follows_references_and_mentions_by_the_shortest_way() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  _field text {\n    kind: prose\n  }\n\n  _field uses {\n    kind: ref\n    many: true\n  }\n}\n");
    write_doc(root, "A.dall", "note A {\n}\n");
    write_doc(root, "B.dall", "note B {\n  uses: @A\n}\n");
    write_doc(root, "C.dall", "note C {\n  text: \"See @A.\"\n  uses: @B\n}\n");
    write_doc(root, "D.dall", "note D {\n  text: \"See @A.\"\n}\n");
    write_doc(root, "E.dall", "note E {\n  uses: @D\n}\n");
    let found = parse_json(&run(root, &["impact", "A", "--json"]));
    let found: Vec<_> = found["data"]["dependents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["id"].as_str().unwrap(), item["distance"].as_u64().unwrap(), item["mention"].as_bool().unwrap()))
        .collect();
    assert_eq!(found, [("B", 1, false), ("C", 1, true), ("D", 1, true), ("E", 2, false)]);
}

#[test]
fn a_node_edited_by_hand_is_read_with_a_warning_and_accepted_on_request() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let file = "requirements/FR-07.dall";
    let edited = project.read(file).replacen("  title: \"", "  title: \"Edited ", 1);
    project.write(file, &edited);

    for command in ["get", "refs", "impact", "context"] {
        let output = run(root, &[command, "FR-07", "--json"]);
        assert_eq!(exit_code(&output), 0, "{command}");
        assert_eq!(parse_json(&output)["diagnostics"][0]["code"], "E-HASH-MISMATCH", "{command}");
        let text = run(root, &[command, "FR-07"]);
        let text = String::from_utf8_lossy(&text.stdout).into_owned();
        assert!(text.contains(&format!("dall fmt --write --rehash {file}")), "{command}: {text}");
    }
    let other = run(root, &["get", "MEMBER"]);
    assert_eq!(exit_code(&other), 0);
    assert!(String::from_utf8_lossy(&other.stdout).contains("1 other node(s) were edited without dall"));
    // Everything that writes or publishes still refuses it.
    assert_eq!(exit_code(&run(root, &["check"])), 1);
    assert_eq!(exit_code(&run(root, &["export", "--jsonl"])), 1);
    assert_eq!(exit_code(&run(root, &["fmt", "--write"])), 1);
    assert_eq!(project.read(file), edited);

    // Only what it is asked for.
    assert_eq!(exit_code(&run(root, &["fmt", "--write", "--rehash", "diagrams"])), 1);
    let repaired = run(root, &["fmt", "--write", "--rehash", file, "--json"]);
    assert_eq!(exit_code(&repaired), 0, "{}", String::from_utf8_lossy(&repaired.stdout));
    assert_eq!(parse_json(&repaired)["data"]["changed_files"], serde_json::json!([file]));
    assert!(project.read(file).contains("Edited "));
    let found = parse_json(&run(root, &["check", "--json"]));
    assert_eq!(found["data"]["errors"], 0, "{found}");
    // Nobody has read it yet.
    assert!(found["data"]["by_code"]["W-REF-STALE"].as_u64().unwrap() >= 1, "{found}");
}

#[test]
fn check_summary_lists_errors_and_counts_warnings() {
    let project = TempDir::empty();
    let root = project.path();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  child: note\n\n  _field body {\n    kind: prose\n  }\n}\n");
    for id in ["A", "B"] {
        write_doc(root, &format!("{id}.dall"), &format!("note {id} {{\n  body: \"See @nobody.\"\n\n  note {id}1 {{\n  }}\n}}\n"));
    }
    let output = run(root, &["check", "--summary"]);
    assert_eq!(exit_code(&output), 0);
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(text, "2 W-ACK-MISSING\n2 W-MENTION-UNRESOLVED\nOK: 4 nodes, 2 files, 0 typed refs, 0 errors, 4 warnings\n");
    let strict = run(root, &["check", "--summary", "--strict", "--json"]);
    assert_eq!(exit_code(&strict), 1, "it still fails");
    let strict = parse_json(&strict);
    assert_eq!(strict["omitted_diagnostics"], strict["data"]["by_code"]);
    assert!(strict["diagnostics"].as_array().unwrap().is_empty(), "{strict}");

    write_doc(root, "C.dall", "note A {\n  body: \"C\"\n}\n");
    let failed = parse_json(&run(root, &["check", "--summary", "--json"]));
    assert_eq!(failed["diagnostics"].as_array().unwrap().len(), 1, "{failed}");
    assert_eq!(failed["diagnostics"][0]["code"], "E-ID-DUPLICATE");
    // A rejection does not repeat them either.
    let rejected = parse_json(&run(root, &["get", "A", "--json"]));
    assert_eq!(rejected["diagnostics"].as_array().unwrap().len(), 1, "{rejected}");
    assert_eq!(rejected["omitted_diagnostics"]["W-ACK-MISSING"], 2);
}

#[test]
fn schema_shows_only_the_types_asked_for() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let names = |args: &[&str]| -> Vec<String> {
        let output = run(root, args);
        assert_eq!(exit_code(&output), 0, "{args:?}");
        parse_json(&output)["data"]["types"].as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(names(&["schema", "get", "_std::docs::fr", "--json"]), ["_std::docs::fr"]);
    assert_eq!(names(&["schema", "get", "rule", "ac", "--json"]), ["_std::docs::ac", "_std::docs::rule"]);
    let both = run(root, &["schema", "get", "fr"]);
    assert_eq!(exit_code(&both), 1);
    assert!(String::from_utf8_lossy(&both.stdout).contains("_std::docs::fr, demo::fr"), "the project has its own");
    let used = names(&["schema", "get", "--json"]);
    assert_eq!(names(&["schema", "list", "--json"]), used);
    // The library is known although nothing uses it.
    assert!(!used.contains(&"_std::docs::nfr".to_string()));
    assert_eq!(names(&["schema", "get", "nfr", "--json"]), ["_std::docs::nfr"]);
    let list = run(root, &["schema", "list"]);
    assert_eq!(String::from_utf8_lossy(&list.stdout).lines().count(), used.len());
    let unknown = run(root, &["schema", "get", "nothing", "--json"]);
    assert_eq!(exit_code(&unknown), 1);
    assert_eq!(parse_json(&unknown)["diagnostics"][0]["code"], "E-NOT-FOUND");
}
