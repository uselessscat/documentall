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
    let project = TempDir::copy_of("demo");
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
fn schema_json_is_pure_json_with_types_roles_coverage_and_reserved() {
    let project = TempDir::copy_of("demo");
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
        json!(["_nid", "_hash", "_ack", "_flag", "_test"])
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
    assert!(rfc_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "current"));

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
fn as_of_validation_and_source_expiry_block_check() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let ops = write_ops(
        root,
        "ops.json",
        json!({"ops": [{"op": "set", "id": "FR-07", "field": "priority", "value": {"kind": "bare", "value": "should"}}]}),
    );
    let ops_arg = ops.to_string_lossy().into_owned();
    for args in [
        vec!["check", "--as-of", "2027-02-30", "--json"],
        vec!["check", "--as-of=2027-13-01", "--json"],
        vec!["get", "FR-07", "--as-of", "2027-1-1", "--json"],
        vec!["refs", "FR-07", "--as-of", "0000-01-01", "--json"],
        vec!["impact", "FR-07", "--as-of", "2027-04-31", "--json"],
        vec!["context", "FR-07", "--as-of", "abc", "--json"],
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    rewrite_doc(root, "sources/RFC-9110.dall", |t| {
        t.replace("2027-06-01", "2020-01-01")
    });
    for args in [
        vec!["get", "FR-07", "--json"],
        vec!["refs", "FR-07", "--json"],
        vec!["impact", "FR-07", "--json"],
        vec!["context", "FR-07", "--json"],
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
    let with_coverage = run(root, &["get", "FR-07", "--json"]);
    assert_eq!(exit_code(&with_coverage), 0);
    let coverage_json = parse_json(&with_coverage);
    assert!(coverage_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"].as_str().unwrap().contains("COVERAGE")));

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
    let sources = run(root, &["sources", "--json"]);
    assert_eq!(exit_code(&sources), 1);
}

#[test]
fn context_and_get_report_source_status_with_effective_as_of() {
    let project = TempDir::copy_of("demo");
    let root = project.path();
    rewrite_doc(root, "decisions/ADR-CARD-2.dall", |t| {
        t.replace(
            "  relates: @FR-07 as relates_to\n",
            "  relates: @FR-07 as relates_to\n  source: @RFC-9110\n",
        )
    });
    let context = run(
        root,
        &["context", "ADR-CARD-2", "--as-of", "2027-12-31", "--json"],
    );
    assert_eq!(exit_code(&context), 0);
    let context_json = parse_json(&context);
    let text = context_json["data"]["text"].as_str().unwrap();
    assert!(text.contains("source RFC-9110: expired"), "{text}");
    let get = run(
        root,
        &["get", "ADR-CARD-2", "--as-of", "2027-12-31", "--json"],
    );
    let get_json = parse_json(&get);
    assert!(get_json["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == "RFC-9110" && s["status"] == "expired"));
    let get_current = run(
        root,
        &["get", "ADR-CARD-2", "--as-of", "2026-12-22", "--json"],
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
    let current = TempDir::copy_of("demo");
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

    let expired = TempDir::copy_of("demo");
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

    let modified = TempDir::copy_of("demo");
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

    let no_snapshot = TempDir::copy_of("demo");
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

    let pending = TempDir::copy_of("demo");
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

    rewrite_doc(root, "requirements/FR-07.dall", |t| {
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
    let project = TempDir::copy_of("demo");
    let root = project.path();
    let json_cases: &[&[&str]] = &[
        &["--json", "--definitely-unknown"],
        &["bogus", "--json"],
        &["get", "--json"],
        &["context", "FR-07", "--max-bytes", "nope", "--json"],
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
    let project = TempDir::copy_of("demo");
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

    let schema = parse_json(&run(root, &["schema", "--json"]));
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
