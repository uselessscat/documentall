//! Links from documents to the tests of the code (`_test`).

use serde_json::Value;

use crate::common::{dall, dall_ok, exit_code, parse_json, repo, write_doc, TempDir};

const CODE: &str = "#[test]\nfn adds() {\n    assert_eq!(1 + 1, 2);\n}\n";

/// Code in `code/`, and documentation next to it in `docs/`.
fn project() -> TempDir {
    let dir = TempDir::empty();
    dir.write(
        "docs/documentall.toml",
        "name = \"p\"\n\n[tests.code]\nkind = \"code\"\nroot = \"..\"\npaths = [\"code\"]\n",
    );
    dir.write(
        "docs/types.dall",
        "_type req {\n  _test: code\n  child: ac\n}\n\n_type ac {\n  _test: code\n}\n",
    );
    dir.write("code/math.rs", CODE);
    dir
}

fn document(dir: &TempDir, source: &str) {
    write_doc(dir, "docs/R.dall", source);
}

fn diagnostics(dir: &TempDir) -> Vec<(String, String)> {
    let output = dall(&dir.path().join("docs"), &["check", "--json"]);
    let json = parse_json(&output);
    json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let text = |key: &str| item[key].as_str().unwrap_or("").to_string();
            (text("code"), text("node"))
        })
        .collect()
}

fn codes(dir: &TempDir) -> Vec<String> {
    diagnostics(dir).into_iter().map(|(code, _)| code).collect()
}

fn acknowledge(dir: &TempDir, id: &str) {
    let root = dir.path().join("docs");
    let node: Value = serde_json::from_str(&dall_ok(&root, &["get", id, "--json"])).unwrap();
    let hash = node["data"]["node"]["subtree_hash"].as_str().unwrap().to_string();
    dall_ok(&root, &["ack", id, "--at", &hash]);
}

#[test]
fn a_test_without_a_document_is_reported_and_strict_fails() {
    let dir = project();
    let root = dir.path().join("docs");
    document(&dir, "req R {\n}\n");
    let output = dall(&root, &["check", "--json"]);
    assert_eq!(exit_code(&output), 0);
    let finding = &parse_json(&output)["diagnostics"][0];
    assert_eq!(finding["code"], "W-TEST-UNLINKED");
    assert_eq!(finding["file"], "code/math.rs");
    assert_eq!(finding["line"], 1);
    assert_eq!(exit_code(&dall(&root, &["check", "--strict"])), 1);
}

#[test]
fn a_strategy_can_make_tests_without_a_document_fail_the_check() {
    let dir = project();
    let root = dir.path().join("docs");
    let config = dir.read("docs/documentall.toml");
    dir.write("docs/documentall.toml", &format!("{config}unlinked = \"warning\"\n"));
    document(&dir, "req R {\n}\n");
    assert_eq!(exit_code(&dall(&root, &["check"])), 0);

    dir.write("docs/documentall.toml", &format!("{config}unlinked = \"error\"\n"));
    let output = dall(&root, &["check", "--json"]);
    assert_eq!(exit_code(&output), 1);
    let finding = &parse_json(&output)["diagnostics"][0];
    assert_eq!((&finding["code"], &finding["severity"]), (&"W-TEST-UNLINKED".into(), &"error".into()));

    // It never blocks reading, nor the edit that links the test.
    dall_ok(&root, &["get", "R"]);
    let ops = r#"{"ops":[{"op":"add","id":"R","field":"_test","value":{"kind":"string","text":"code/math.rs::adds"}}]}"#;
    dir.write("docs/ops.json", ops);
    dall_ok(&root, &["apply", "--write", "--ops", "ops.json"]);
    assert_eq!(exit_code(&dall(&root, &["check"])), 0);
}

#[test]
fn changing_a_linked_test_makes_its_documents_stale() {
    let dir = project();
    document(
        &dir,
        "req R {\n\n  ac A {\n    _test: \"code/math.rs::adds\"\n  }\n}\n",
    );
    assert_eq!(diagnostics(&dir), [("W-ACK-MISSING".into(), "R".into())]);
    acknowledge(&dir, "R");
    assert!(codes(&dir).is_empty());

    // Layout and comments are not changes.
    dir.write("code/math.rs", "#[test]\nfn adds() { /* sum */ assert_eq!(1 + 1, 2,); }\n");
    assert!(codes(&dir).is_empty());

    dir.write("code/math.rs", &CODE.replace('2', "3"));
    assert_eq!(diagnostics(&dir), [("W-REF-STALE".into(), "R".into())]);

    // Whoever reads the document again learns where its tests are.
    let context = dall_ok(&dir.path().join("docs"), &["context", "R"]);
    assert!(context.contains("test A code:code/math.rs::adds: found (code/math.rs:1)"), "{context}");
}

#[test]
fn a_lone_document_with_tests_needs_an_acknowledgement() {
    let dir = project();
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n}\n");
    assert_eq!(diagnostics(&dir), [("W-ACK-MISSING".into(), "R".into())]);
    acknowledge(&dir, "R");
    dir.write("code/math.rs", &CODE.replace('2', "3"));
    assert_eq!(diagnostics(&dir), [("W-REF-STALE".into(), "R".into())]);
}

#[test]
fn a_renamed_test_breaks_its_link_without_blocking_reads() {
    let dir = project();
    let root = dir.path().join("docs");
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n}\n");
    acknowledge(&dir, "R");
    let revision = |dir: &TempDir| {
        parse_json(&dall(&dir.path().join("docs"), &["check", "--json"]))["revision"].clone()
    };
    let before = revision(&dir);
    dir.write("code/math.rs", &CODE.replace("adds", "sums"));
    let mut found = codes(&dir);
    found.sort();
    assert_eq!(found, ["W-REF-STALE", "W-TEST-NOT-FOUND", "W-TEST-UNLINKED"]);
    assert_ne!(before, revision(&dir));
    dall_ok(&root, &["get", "R"]);
}

#[test]
fn strategies_need_a_valid_configuration_and_form() {
    let dir = project();
    document(&dir, "req R {\n  _test: code\n}\n");
    assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()));
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n  _test: \"code:code/math.rs::adds\"\n}\n");
    assert!(codes(&dir).contains(&"E-FIELD-DUPLICATE".to_string()));

    for (tests, code) in [
        ("[tests.other]\nkind = \"file\"", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"magic\"", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"code\"\npaths = []", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"code\"\npaths = [\"../code\"]", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"code\"\nroot = \"/\"\npaths = [\"code\"]", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"lcov\"\npaths = [\"lcov.info\"]", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"command\"\ncommand = []", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"code\"\npaths = [\"code\"]\nunlinked = \"never\"", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"url\"\nunlinked = \"error\"", "E-PROFILE-INVALID"),
        ("[tests.code]\nkind = \"code\"\nroot = \"..\"\npaths = [\"nowhere\"]", "E-IO"),
    ] {
        dir.write("docs/documentall.toml", &format!("name = \"p\"\n{tests}\n"));
        let mut found = codes(&dir);
        found.dedup();
        assert_eq!(found, [code], "{tests}");
    }

    // A document cannot use what its type does not declare.
    let dir = project();
    dir.write("docs/types.dall", "_type req {\n}\n");
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n}\n");
    assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()));
}

/// A type with one strategy, `x`, and a document with one target.
fn evidence(strategy: &str, target: &str) -> TempDir {
    let dir = TempDir::empty();
    dir.write("docs/documentall.toml", &format!("name = \"p\"\n\n[tests.x]\n{strategy}\n"));
    dir.write("docs/types.dall", "_type req {\n  _test: x\n}\n");
    document(&dir, &format!("req R {{\n  _test: \"{target}\"\n}}\n"));
    acknowledge(&dir, "R");
    dir
}

#[test]
fn a_changed_evidence_file_makes_its_document_stale() {
    let dir = evidence("kind = \"file\"\nroot = \"..\"", "audit.txt");
    assert!(codes(&dir).contains(&"W-TEST-NOT-FOUND".to_string()));
    dir.write("audit.txt", "one");
    acknowledge(&dir, "R");
    assert!(codes(&dir).is_empty());
    dir.write("audit.txt", "two");
    assert_eq!(codes(&dir), ["W-REF-STALE"]);
}

#[test]
fn reports_are_read_without_making_acknowledgements_stale() {
    let dir = evidence("kind = \"junit\"\npaths = [\"run.xml\"]", "math::adds");
    assert_eq!(codes(&dir), ["W-TEST-NO-RESULT"]);
    let report = |inside: &str| {
        format!("<testsuite name=\"math\"><testcase name=\"adds\">{inside}</testcase></testsuite>")
    };
    dir.write("docs/run.xml", &report("<failure/>"));
    assert_eq!(codes(&dir), ["W-TEST-FAILED"]);
    dir.write("docs/run.xml", &report(""));
    assert!(codes(&dir).is_empty());
    dir.write("docs/run.xml", "<testsuite>");
    let mut found = codes(&dir);
    found.sort();
    assert_eq!(found, ["W-TEST-NO-RESULT", "W-TEST-REPORT"]);

    let dir = evidence("kind = \"lcov\"\npaths = [\"lcov.info\"]\nmin = 60", "src/a.rs");
    dir.write("docs/lcov.info", "SF:src/a.rs\nDA:1,1\nDA:2,0\nend_of_record\n");
    assert_eq!(codes(&dir), ["W-TEST-COVERAGE"]);
    dir.write("docs/lcov.info", "SF:src/a.rs\nDA:1,1\nDA:2,4\nend_of_record\n");
    assert!(codes(&dir).is_empty());
}

#[test]
fn a_url_is_only_checked_by_its_form() {
    let dir = evidence("kind = \"url\"", "https://ci.example/run/7");
    assert!(codes(&dir).is_empty());
    document(&dir, "req R {\n  _test: \"run 7\"\n}\n");
    assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()));
}

#[cfg(unix)]
#[test]
fn programs_run_only_on_request_and_their_exit_code_decides() {
    let dir = evidence(
        "kind = \"command\"\ncommand = [\"sh\", \"-c\", \"echo $1 >> ran; echo no $1; test -f $1\", \"lint\"]\ntimeout = 5",
        "clean.rs",
    );
    let root = dir.path().join("docs");
    let run = || {
        let output = dall(&root, &["check", "--run", "--json"]);
        let json = parse_json(&output);
        (json["diagnostics"].clone(), json["revision"].clone())
    };
    // Reading a project never executes what it declares.
    for args in [&["check", "--strict"][..], &["get", "R"], &["context", "R"], &["export", "--jsonl"]] {
        dall_ok(&root, args);
    }
    assert!(!root.join("ran").exists());

    let (found, revision) = run();
    assert_eq!(found[0]["code"], "W-TEST-FAILED");
    assert!(found[0]["message"].as_str().unwrap().contains("exit 1: no clean.rs"), "{found}");
    assert_eq!(exit_code(&dall(&root, &["check", "--run", "--strict"])), 1);
    dir.write("docs/clean.rs", "");
    assert_eq!(run(), (serde_json::json!([]), revision));

    for (command, reason) in [("[\"sleep\", \"9\"]\ntimeout = 1", "more than 1 s"), ("[\"no-such-program\"]", "could not run")] {
        dir.write(
            "docs/documentall.toml",
            &format!("name = \"p\"\n\n[tests.x]\nkind = \"command\"\ncommand = {command}\n"),
        );
        // `sleep` adds up its arguments, so the target is a number too.
        document(&dir, "req R {\n  _test: \"1\"\n}\n");
        let (found, _) = run();
        let failed = found.as_array().unwrap().iter().find(|item| item["code"] == "W-TEST-FAILED");
        assert!(failed.unwrap()["message"].as_str().unwrap().contains(reason), "{found}");
    }
}

#[test]
fn a_type_with_several_strategies_needs_their_names() {
    let dir = project();
    dir.write(
        "docs/documentall.toml",
        "name = \"p\"\n\n[tests.code]\nkind = \"code\"\nroot = \"..\"\npaths = [\"code\"]\n\n[tests.run]\nkind = \"url\"\n",
    );
    dir.write("docs/types.dall", "_type base {\n  _test: run\n}\n\n_type req + base {\n  _test: code\n}\n");
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n}\n");
    assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()));
    document(&dir, "req R {\n}\n");

    let root = dir.path().join("docs");
    let add = |value: &str| {
        let ops = serde_json::json!({ "ops": [
            { "op": "add", "id": "R", "field": "_test", "value": { "kind": "string", "text": value } },
        ]});
        dir.write("docs/ops.json", &ops.to_string());
        dall_ok(&root, &["apply", "--write", "--ops", "ops.json"]);
    };
    add("code:code/math.rs::adds");
    add("run:https://ci.example/run/7");
    acknowledge(&dir, "R");
    assert!(codes(&dir).is_empty());
    let node: Value = serde_json::from_str(&dall_ok(&root, &["get", "R", "--json"])).unwrap();
    let tests = &node["data"]["node"]["tests"];
    assert_eq!((&tests[0]["strategy"], &tests[0]["status"]), (&"code".into(), &"found".into()));
    assert_eq!((&tests[1]["target"], &tests[1]["status"]), (&"https://ci.example/run/7".into(), &"unchecked".into()));
}

#[test]
fn a_coverage_rule_asks_for_evidence_only_at_a_stage() {
    let dir = project();
    dir.write(
        "docs/types.dall",
        "_type req {\n  _test: code\n\n  _field status {\n    kind: enum\n    values: approved\n    values: implemented\n  }\n}\n\n_coverage done_has_test {\n  field: _test\n  kind: requires_ref\n  message: \"No evidence\"\n  severity: error\n  source_type: req\n  when_field: status\n  when_value: implemented\n}\n",
    );
    let status = |status: &str, link: &str| {
        document(&dir, &format!("req R {{\n{link}  status: {status}\n}}\n"));
        codes(&dir).contains(&"E-COVERAGE-REQUIRES_REF".to_string())
    };
    assert!(!status("approved", ""));
    assert!(status("implemented", ""));
    assert!(!status("implemented", "  _test: \"code/math.rs::adds\"\n"));
}

/// The documentation of this repository is held to what the tool offers: a
/// new or changed test does not pass until its document was read again.
#[test]
fn the_documentation_of_this_project_is_up_to_date() {
    let docs = repo("docs");
    // The published crate carries the tests, but not the documentation.
    if !docs.is_dir() {
        return;
    }
    // Results come from the run that this test is part of, so they cannot be
    // asked for here: CI checks them when every report is there.
    let results = ["W-TEST-NO-RESULT", "W-TEST-FAILED", "W-TEST-COVERAGE", "W-TEST-REPORT"];
    let json = parse_json(&dall(&docs, &["check", "--strict", "--json"]));
    let found: Vec<&Value> = json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| !results.contains(&item["code"].as_str().unwrap()))
        .collect();
    assert!(found.is_empty(), "{found:#?}");
}
