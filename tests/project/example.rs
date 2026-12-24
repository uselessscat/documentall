//! The `library` example is complete and has no findings.

use crate::common::{dall, parse_json, project_dir};

use documentall::identity::{explicit_hash, explicit_nid, is_valid_hash, is_valid_nid, node_hash};
use documentall::model::Value;
use documentall::profile::FieldType;
use documentall::query;
use documentall::validate::{load_project, validate_project, LoadedProject};

const AS_OF: &str = "2026-12-22";

fn load_library() -> LoadedProject {
    load_project(&project_dir("library"), Some(AS_OF))
        .expect("tests/fixtures/projects/library should load")
}

#[test]
fn library_golden_files_nodes_refs_assets_order_edges_identity_and_coverage() {
    let project = load_library();
    assert_eq!(project.profile.project, "documentall-library");
    assert_eq!(project.files.len(), 7, "7 document .dall files");
    assert!(
        project
            .profile_files
            .iter()
            .any(|f| f.path == "types/library.dall"),
        "definition files participate in the project"
    );

    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        diagnostics.is_empty(),
        "tests/fixtures/projects/library must have no errors or warnings: {diagnostics:?}"
    );

    let nodes = project.all_nodes();
    assert_eq!(nodes.len(), 18, "18 nodes including children");

    let mut typed_refs: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut asset_fields: Vec<(String, String, String)> = Vec::new();
    for node in &nodes {
        let type_def = project
            .profile
            .types
            .get(&node.kind)
            .unwrap_or_else(|| panic!("unknown type {}", node.kind));
        for field in &node.fields {
            match &field.value {
                Value::Ref { id, role } => {
                    typed_refs.push((node.id.clone(), field.key.clone(), id.clone(), role.clone()))
                }
                Value::String { value } => {
                    let def = type_def
                        .fields
                        .get(&field.key)
                        .unwrap_or_else(|| panic!("unknown field {}.{}", node.kind, field.key));
                    if def.field_type == FieldType::Asset {
                        asset_fields.push((node.id.clone(), field.key.clone(), value.clone()));
                    }
                }
                _ => {}
            }
        }
    }

    assert_eq!(typed_refs.len(), 9, "9 exact typed references");
    let mut sorted_refs = typed_refs.clone();
    sorted_refs.sort();
    let mut expected_refs = vec![
        (
            "FR-07".to_string(),
            "derives_from".to_string(),
            "BOOK-LOAN".to_string(),
            None,
        ),
        (
            "FR-07".to_string(),
            "relates".to_string(),
            "ADR-CARD-2".to_string(),
            Some("constrained_by".to_string()),
        ),
        (
            "ADR-CARD-2".to_string(),
            "relates".to_string(),
            "OBL-07".to_string(),
            Some("satisfies".to_string()),
        ),
        (
            "ADR-CARD-2".to_string(),
            "supersedes".to_string(),
            "ADR-CARD-1".to_string(),
            None,
        ),
        (
            "BOOK-LOAN.CHECK-1".to_string(),
            "applies_to".to_string(),
            "BOOK-LOAN.ACTIVITY-1".to_string(),
            None,
        ),
        (
            "BOOK-LOAN.ACTIVITY-2".to_string(),
            "follows".to_string(),
            "BOOK-LOAN.ACTIVITY-1".to_string(),
            None,
        ),
        (
            "BOOK-LOAN.METRIC-1".to_string(),
            "source".to_string(),
            "BOOK-LOAN.ACTIVITY-2".to_string(),
            None,
        ),
        (
            "BOOK-LOAN.BOUNDARY-1".to_string(),
            "next".to_string(),
            "BOOK-RETURN".to_string(),
            None,
        ),
        (
            "BOOK-RETURN.ACTIVITY-1".to_string(),
            "follows".to_string(),
            "BOOK-LOAN.ACTIVITY-2".to_string(),
            None,
        ),
    ];
    expected_refs.sort();
    assert_eq!(sorted_refs, expected_refs, "expected typed edges");

    asset_fields.sort();
    assert_eq!(asset_fields.len(), 3, "3 asset fields");
    assert_eq!(
        asset_fields,
        vec![
            (
                "BOOK-LOAN".to_string(),
                "bpmn".to_string(),
                "assets/bpmn/BOOK-LOAN.bpmn".to_string(),
            ),
            (
                "EV-LOAN-1".to_string(),
                "schema".to_string(),
                "assets/contracts/loan-updated.schema.json".to_string(),
            ),
            (
                "LEGAL-LOAN".to_string(),
                "source".to_string(),
                "assets/policies/OBL-07.rst".to_string(),
            ),
        ]
    );

    let process = project.find_node("BOOK-LOAN").expect("process BOOK-LOAN");
    let child_ids: Vec<&str> = process.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        child_ids,
        vec![
            "BOOK-LOAN.ACTIVITY-1",
            "BOOK-LOAN.CHECK-1",
            "BOOK-LOAN.ACTIVITY-2",
            "BOOK-LOAN.METRIC-1",
            "BOOK-LOAN.BOUNDARY-1",
        ],
        "exact child order of BOOK-LOAN"
    );

    // Canonical kinds: the library requirement uses a composed project type and
    // everything else comes from the standard library namespace.
    assert_eq!(project.find_node("FR-07").unwrap().kind, "library::fr");
    for (id, kind) in [
        ("ADR-CARD-1", "_std::docs::adr"),
        ("ADR-CARD-2", "_std::docs::adr"),
    ] {
        let adr = project
            .find_node(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(adr.kind, kind);
    }
    let obligation = project.find_node("OBL-07").expect("OBL-07 exists");
    assert_eq!(obligation.kind, "_std::docs::obligation");
    assert_eq!(
        project.parent_of("OBL-07").map(|node| node.id.as_str()),
        Some("LEGAL-LOAN")
    );

    // The composed library type unions the standard fields and adds its own.
    let library_fr = &project.profile.types["library::fr"];
    assert_eq!(library_fr.components, vec!["_std::docs::fr".to_string()]);
    assert!(library_fr.fields.contains_key("risk_class"));
    assert!(library_fr.fields.contains_key("statement"));
    assert_eq!(library_fr.fields["statement"].origin, "_std::docs::fr");
    assert_eq!(library_fr.fields["risk_class"].origin, "library::fr");
    assert_eq!(library_fr.children, vec!["_std::docs::ac".to_string()]);

    // Explicit identity and local hashes are valid, unique and deterministic.
    let second = load_library();
    let second_nodes = second.all_nodes();
    assert_eq!(nodes.len(), second_nodes.len());
    let mut seen_nids = std::collections::BTreeSet::new();
    for (a, b) in nodes.iter().zip(second_nodes.iter()) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.kind, b.kind);
        let nid = explicit_nid(a).expect("_nid present");
        assert!(is_valid_nid(nid), "{nid}");
        assert!(seen_nids.insert(nid.to_string()), "duplicate nid {nid}");
        assert_eq!(nid, explicit_nid(b).unwrap());
        let hash = explicit_hash(a).expect("_hash present");
        assert!(is_valid_hash(hash), "{hash}");
        assert_eq!(hash, node_hash(a));
        assert_eq!(hash, node_hash(b));
    }

    let gaps = query::trace_gaps(&project, Some(AS_OF));
    assert!(gaps["gaps"].as_array().unwrap().is_empty());
    assert!(query::trace_gap_diagnostics(&project, Some(AS_OF)).is_empty());
}

#[test]
fn library_cli_check_reports_expected_counts() {
    let output = dall(&project_dir("library"), &["check", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["ok"], true);
    assert_eq!(json["data"]["files"], 7);
    assert_eq!(json["data"]["nodes"], 18);
    assert_eq!(json["data"]["typed_refs"], 9);
    assert_eq!(json["data"]["errors"], 0);
    assert_eq!(json["data"]["warnings"], 0);
    assert!(json["diagnostics"].as_array().unwrap().is_empty());
}

#[test]
fn library_cli_fmt_check_is_canonical() {
    let output = dall(&project_dir("library"), &["fmt", "--check", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert!(json["data"]["changed_files"].as_array().unwrap().is_empty());
}
