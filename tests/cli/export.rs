use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::time::{Duration, Instant};

use crate::common::{
    dall, dall_ok, export, node, project_dir, records, repo, write_doc, TempDir, AS_OF,
};
use serde_json::Value;

/// `UPDATE_GOLDEN=1 cargo test --test cli export` rewrites the files. Any
/// difference is a contract change: additive ones keep the version, the rest
/// need a new `export_version`.
fn check_golden(example: &str, golden: &str) {
    let path = repo(&format!("tests/fixtures/export/{golden}"));
    let version = format!(r#""version":"{}""#, env!("CARGO_PKG_VERSION"));
    let actual = export(&project_dir(example)).replacen(&version, r#""version":"<VERSION>""#, 1);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::write(&path, &actual).unwrap();
    }
    let expected = fs::read_to_string(&path).unwrap();
    for (number, (left, right)) in actual.lines().zip(expected.lines()).enumerate() {
        assert_eq!(left, right, "{golden} line {}", number + 1);
    }
    assert_eq!(actual, expected);
}

#[test]
fn library_export_matches_golden() {
    check_golden("library", "library.jsonl");
}

#[test]
fn demo_export_matches_golden() {
    check_golden("demo", "demo.jsonl");
}

#[test]
fn export_starts_with_manifest_and_profile_and_counts_agree() {
    let records = records(&export(&project_dir("library")));
    assert_eq!(records[0]["record"], "manifest");
    assert_eq!(records[0]["format"], "documentall.export");
    assert_eq!(records[0]["export_version"], 1);
    assert_eq!(records[0]["as_of"], AS_OF);
    assert_eq!(records[1]["record"], "profile");
    let count = |kind: &str| records.iter().filter(|r| r["record"] == kind).count();
    let counts = &records[0]["counts"];
    assert_eq!(counts["nodes"], count("node"));
    assert_eq!(counts["relations"], count("relation"));
    assert_eq!(counts["diagnostics"], count("diagnostic"));
    assert_eq!(counts["gaps"], count("gap"));
    let ids: BTreeSet<&str> = records
        .iter()
        .filter(|r| r["record"] == "node")
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    for relation in records.iter().filter(|r| r["record"] == "relation") {
        assert!(ids.contains(relation["from"].as_str().unwrap()));
        assert!(ids.contains(relation["to"].as_str().unwrap()));
    }
}

#[test]
fn export_does_not_depend_on_location_and_never_mentions_it() {
    let copy = TempDir::copy_of("library");
    let first = export(copy.path());
    assert_eq!(first, export(copy.path()));
    assert_eq!(first, export(&project_dir("library")));
    assert!(!first.contains(copy.path().to_str().unwrap()));
}

#[test]
fn as_of_drives_the_source_status() {
    let demo = project_dir("demo");
    let status = |as_of: &str| {
        let output = dall_ok(&demo, &["export", "--jsonl", "--as-of", as_of]);
        records(&output)
            .iter()
            .filter(|r| r["record"] == "node" && !r["source_status"].is_null())
            .map(|r| r["source_status"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_ne!(status(AS_OF), status("2099-01-01"));
    assert!(status("2099-01-01").contains(&"expired".to_string()));
}

#[test]
fn out_writes_the_same_bytes_and_refuses_model_files() {
    let copy = TempDir::copy_of("library");
    let out = TempDir::empty();
    let file = out.path().join("model.jsonl");
    let args = ["export", "--jsonl", "--as-of", AS_OF, "--out"];
    dall_ok(
        copy.path(),
        &[&args[..], &[file.to_str().unwrap()]].concat(),
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), export(copy.path()));

    let model = copy.path().join("requirements/FR-07.dall");
    let before = fs::read(&model).unwrap();
    let refused = dall(
        copy.path(),
        &[&args[..], &[model.to_str().unwrap()]].concat(),
    );
    assert!(!refused.status.success());
    assert_eq!(fs::read(&model).unwrap(), before);
}

#[test]
fn json_envelope_carries_the_same_records() {
    let library = project_dir("library");
    let envelope: Value =
        serde_json::from_str(&dall_ok(&library, &["--json", "export", "--as-of", AS_OF])).unwrap();
    assert_eq!(envelope["ok"], true);
    let expected = records(&export(&library));
    assert_eq!(envelope["data"]["records"].as_array().unwrap(), &expected);
    assert_eq!(envelope["revision"], expected[0]["revision"]);
}

#[test]
fn broken_models_are_not_exported() {
    let copy = TempDir::copy_of("library");
    let text = copy.read("requirements/FR-07.dall");
    copy.write(
        "requirements/FR-07.dall",
        &text.replace("@BOOK-LOAN", "@NOPE"),
    );
    let output = dall(copy.path(), &["export", "--jsonl"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
}

#[test]
fn html_export_is_a_folder_with_separate_assets_data_and_scripts() {
    let copy = TempDir::copy_of("library");
    let text = copy.read("requirements/FR-07.dall");
    write_doc(
        &copy,
        "requirements/FR-07.dall",
        &text.replace(
            "Require a library card",
            "</script><script>alert(1)</script>",
        ),
    );
    let out = TempDir::empty();
    let dir = out.path().join("my-site");
    dall_ok(copy.path(), &["export", "--html", dir.to_str().unwrap()]);
    assert!(dir.is_dir());
    for file in ["index.html", "app.js", "app.css", "data.js"] {
        assert!(dir.join(file).is_file(), "missing {file}");
    }
    let html = fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(!html.contains("<script>alert(1)"));
    assert!(!html.contains("__DALL_EXPORT__") && !html.contains("__DALL_ASSETS__"));
    assert!(html.contains("connect-src 'none'"));
    assert!(html.contains("src=\"./data.js\"") && html.contains("src=\"./app.js\""));
    assert!(html.contains("href=\"./app.css\""));
    assert!(!html.contains("type=\"module\""));
    for external in ["src=\"http", "href=\"http", "src=\"//", "href=\"//"] {
        assert!(!html.contains(external), "unexpected {external}");
    }
    let data = fs::read_to_string(dir.join("data.js")).unwrap();
    assert!(data.contains("globalThis.__DALL_EXPORT__"));
    assert!(data.contains("assets/bpmn/BOOK-LOAN.bpmn"));
    assert!(dir.join("assets/bpmn/BOOK-LOAN.bpmn").is_file());
    assert!(!data.contains("data:"));
    assert!(!html.contains("data:application"));
}

#[test]
fn html_export_accepts_the_html_filename_shorthand() {
    let copy = TempDir::copy_of("library");
    let out = TempDir::empty();
    let file = out.path().join("model.html");
    dall_ok(copy.path(), &["export", "--html", file.to_str().unwrap()]);
    let dir = out.path().join("model");
    assert!(dir.join("index.html").is_file());
    assert!(!file.exists());
}

#[test]
fn html_export_without_a_folder_uses_the_project_name() {
    let copy = TempDir::copy_of("library");
    let cwd = TempDir::empty();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
        .current_dir(cwd.path())
        .arg("--root")
        .arg(copy.path())
        .args(["export", "--html"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(cwd.path().join("documentall-library/index.html").is_file());
}

#[test]
fn unresolved_flag_and_ack_state_are_exported() {
    let copy = TempDir::copy_of("library");
    let text = copy.read("requirements/FR-07.dall");
    copy.write(
        "requirements/FR-07.dall",
        &text.replace("  derives_from:", "  _flag: suspicious\n  derives_from:"),
    );
    let records = records(&export(copy.path()));
    let flagged = node(&records, "FR-07");
    assert_eq!(flagged["flag"], "suspicious");
    assert_eq!(flagged["ack_status"], "ok");
}

/// 400 processes with ten activities each: 4,400 nodes and 8,390 edges.
#[test]
fn large_model_exports_within_budget() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"large\"\n");
    for process in 0..400 {
        let mut text = format!(
            "use _std::docs::process\nuse _std::docs::activity\n\n_std::docs::process P-{process} {{\n  title: \"Process {process}\"\n"
        );
        for step in 0..10 {
            let previous = match (process, step) {
                (0, 0) => None,
                (_, 0) => Some(format!("P-{}.A-9", process - 1)),
                _ => Some(format!("P-{process}.A-{}", step - 1)),
            };
            let follows = previous.map_or(String::new(), |id| format!("    follows: @{id}\n"));
            write!(
                text,
                "\n  _std::docs::activity P-{process}.A-{step} {{\n    title: \"Step {step}\"\n{follows}  }}\n"
            )
            .unwrap();
        }
        text.push_str("}\n");
        write_doc(&project, &format!("processes/P-{process}.dall"), &text);
    }
    let start = Instant::now();
    let output = export(project.path());
    let elapsed = start.elapsed();
    let manifest = &records(&output)[0];
    assert_eq!(manifest["counts"]["nodes"], 4400);
    assert_eq!(manifest["counts"]["relations"], 3999);
    // Generous for unoptimized builds on shared runners; catches quadratic work.
    assert!(elapsed < Duration::from_secs(20), "took {elapsed:?}");
    eprintln!("exported 4,400 nodes in {elapsed:?}");
}

#[test]
fn unused_standard_definitions_are_never_shown() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"own\"\n");
    project.write("types.dall", "_type note {\n  _field title {\n    kind: string\n  }\n}\n");
    write_doc(&project, "N.dall", "note N {\n  title: \"T\"\n}\n");
    let records = records(&export(project.path()));
    let profile = records.iter().find(|record| record["record"] == "profile").unwrap();
    let schema: Value =
        serde_json::from_str(&dall_ok(project.path(), &["schema", "--json"])).unwrap();
    for shown in [profile, &schema["data"]] {
        let types: Vec<&String> = shown["types"].as_object().unwrap().keys().collect();
        assert_eq!(types, ["note"]);
        assert_eq!(shown["coverage"], serde_json::json!([]));
    }
    assert_eq!(profile["inverse_roles"], serde_json::json!({}));
}
