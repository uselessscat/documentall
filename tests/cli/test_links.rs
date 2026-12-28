//! Links from documents to the tests of the code (`_test`).

use serde_json::Value;

use crate::common::{dall, dall_ok, exit_code, export, parse_json, records, repo, write_doc, TempDir};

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
        "_type req {\n  child: ac\n\n  _check code {\n    strategy: code\n    optional: true\n  }\n}\n\n_type ac {\n  _check code {\n    strategy: code\n    optional: true\n  }\n}\n",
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
    dall_ok(&root, &["review", "ack", "--write", id, "--at", &hash]);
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
    let ops = r#"{"ops":[{"op":"add","id":"R","field":"_test","value":{"kind":"string","value":"code/math.rs::adds"}}]}"#;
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
    dir.write("docs/types.dall", "_type req {\n  _check x {\n    strategy: x\n    optional: true\n  }\n}\n");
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
    for args in [&["check", "--strict"][..], &["get", "R"], &["context", "R"], &["export"]] {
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

/// A project with a shell script as the program of its strategy.
#[cfg(unix)]
fn script(source: &str, timeout: u64) -> TempDir {
    let dir = evidence(
        &format!("kind = \"command\"\ncommand = [\"sh\", \"run.sh\"]\ntimeout = {timeout}"),
        "target",
    );
    dir.write("docs/run.sh", source);
    dir
}

#[cfg(unix)]
#[test]
fn nothing_that_a_program_starts_outlives_it() {
    use std::time::Duration;
    let late = "(sleep 2; touch late) &\n";
    let ended = script(late, 30);
    let expired = script(&format!("{late}sleep 30\n"), 1);
    let interrupted = script(&format!("touch started\n{late}sleep 30\n"), 30);

    let root = interrupted.path().join("docs");
    let mut waiting = std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
        .args(["--root", root.to_str().unwrap(), "check", "--run"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    while !root.join("started").exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let interrupt = ["-INT", &waiting.id().to_string()];
    assert!(std::process::Command::new("kill").args(interrupt).status().unwrap().success());
    // It ends by the signal, as a program that does nothing about it.
    let status = waiting.wait().unwrap();
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(2));

    let check = |dir: &TempDir| {
        parse_json(&dall(&dir.path().join("docs"), &["check", "--run", "--json"]))["diagnostics"].to_string()
    };
    assert_eq!(check(&ended), "[]");
    assert!(check(&expired).contains("more than 1 s"));
    std::thread::sleep(Duration::from_millis(2500));
    for dir in [&ended, &expired, &interrupted] {
        assert!(!dir.path().join("docs/late").exists());
    }
}

#[cfg(unix)]
#[test]
fn a_program_that_never_stops_writing_is_stopped() {
    let dir = script("exec yes 'the same line again and again'\n", 60);
    let output = dall(&dir.path().join("docs"), &["check", "--run", "--json"]);
    let found = parse_json(&output)["diagnostics"].to_string();
    assert!(found.contains("it wrote more than 64 MiB"), "{found}");
}

#[test]
fn a_type_with_several_strategies_needs_their_names() {
    let dir = project();
    dir.write(
        "docs/documentall.toml",
        "name = \"p\"\n\n[tests.code]\nkind = \"code\"\nroot = \"..\"\npaths = [\"code\"]\n\n[tests.run]\nkind = \"url\"\n",
    );
    dir.write("docs/types.dall", "_type base {\n  _check run {\n    strategy: run\n    optional: true\n  }\n}\n\n_type req + base {\n  _check code {\n    strategy: code\n    optional: true\n  }\n}\n");
    document(&dir, "req R {\n  _test: \"code/math.rs::adds\"\n}\n");
    assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()));
    document(&dir, "req R {\n}\n");

    let root = dir.path().join("docs");
    let add = |value: &str| {
        let ops = serde_json::json!({ "ops": [
            { "op": "add", "id": "R", "field": "_test", "value": { "kind": "string", "value": value } },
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
fn a_check_asks_for_evidence_of_its_strategy_only_at_a_stage() {
    let dir = project();
    let config = std::fs::read_to_string(dir.path().join("docs/documentall.toml")).unwrap();
    dir.write("docs/documentall.toml", &format!("{config}\n[tests.run]\nkind = \"url\"\n"));
    let types = |severity: &str| {
        dir.write(
            "docs/types.dall",
            &format!("_type req {{\n  _field status {{\n    kind: enum\n    values: approved\n    values: implemented\n    values: verified\n  }}\n\n  _check run {{\n    strategy: run\n    optional: true\n  }}\n\n  _check done {{\n    strategy: code\n    when_field: status\n    when_value: implemented\n    when_value: verified\n    severity: {severity}\n  }}\n}}\n"),
        );
    };
    let status = |status: &str, link: &str| {
        document(&dir, &format!("req R {{\n{link}  status: {status}\n}}\n"));
        codes(&dir).contains(&"E-CHECK-TEST".to_string())
    };
    types("error");
    assert!(!status("approved", ""));
    assert!(status("implemented", ""));
    assert!(status("verified", ""));
    assert!(!status("implemented", "  _test: \"code:code/math.rs::adds\"\n"));
    // Evidence of another kind does not answer it.
    assert!(status("implemented", "  _test: \"run:https://ci.example/run/7\"\n"));

    // An unfinished document can be read, and the finding says who asks.
    let root = dir.path().join("docs");
    let found = parse_json(&dall(&root, &["get", "R", "--json"]));
    assert_eq!(found["ok"], true, "{found}");
    let gaps = parse_json(&dall(&root, &["trace", "--json"]));
    let message = gaps["data"]["gaps"][0]["message"].as_str().unwrap();
    assert_eq!(message, "'R' with status=implemented|verified needs a '_test' of code (check done of req)");
    types("warning");
    assert!(!status("implemented", ""));
    assert!(codes(&dir).contains(&"W-CHECK-TEST".to_string()));
}

#[test]
fn the_export_answers_each_check_for_each_document_of_its_type() {
    let dir = project();
    dir.write(
        "docs/types.dall",
        "_type req {\n  _field status {\n    kind: enum\n    values: draft\n    values: done\n  }\n\n  _check may {\n    strategy: code\n    optional: true\n  }\n\n  _check named {\n    strategy: field\n    field: status\n    when_field: status\n  }\n\n  _check tested {\n    strategy: code\n    when_field: status\n    when_value: done\n  }\n}\n\n_type unused {\n  _check cited {\n    strategy: incoming\n  }\n}\n",
    );
    let link = |target: &str| format!("  _test: \"code/math.rs::{target}\"\n");
    let documents = [
        ("BAD", "draft", link("gone")),
        ("BARE", "done", String::new()),
        ("DRAFT", "draft", String::new()),
        ("EARLY", "draft", link("adds")),
        ("GOOD", "done", link("adds")),
    ];
    for (id, status, test) in &documents {
        write_doc(&dir, &format!("docs/{id}.dall"), &format!("req {id} {{\n{test}  status: {status}\n}}\n"));
    }
    let records = records(&export(&dir.path().join("docs")));
    let answers = |name: &str| {
        let found = records.iter().find(|record| record["record"] == "check" && record["check"] == name).unwrap();
        assert_eq!(found["type"], "req");
        let mut all: Vec<String> = found["answers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|answer| format!("{} {}", answer["node"].as_str().unwrap(), answer["status"].as_str().unwrap()))
            .collect();
        all.sort();
        (found["state"].as_str().unwrap().to_string(), all.join(", "))
    };
    // Evidence counts at any stage, for and against.
    let (state, tested) = answers("tested");
    assert_eq!(state, "fails");
    assert_eq!(tested, "BAD failed, BARE missing, DRAFT not_applicable, EARLY met, GOOD met");
    let (state, may) = answers("may");
    assert_eq!(state, "fails");
    assert_eq!(may, "BAD failed, BARE not_applicable, DRAFT not_applicable, EARLY met, GOOD met");
    assert_eq!(answers("named").0, "passes");
    // A type without documents has nothing to answer.
    assert!(records.iter().all(|record| record["check"] != "cited"));
    let details: Vec<&str> = records
        .iter()
        .filter(|record| record["record"] == "check" && record["check"] == "tested")
        .flat_map(|record| record["answers"].as_array().unwrap())
        .filter_map(|answer| answer["detail"].as_str())
        .collect();
    assert!(details.iter().any(|detail| detail.starts_with("code/math.rs::gone not found")), "{details:?}");
}

#[test]
fn a_type_asks_for_evidence_with_a_check_and_engine_names_are_taken() {
    let dir = project();
    dir.write("docs/types.dall", "_type req {\n  _test: code\n}\n");
    assert!(codes(&dir).contains(&"E-PROFILE-INVALID".to_string()));
    for name in ["field", "child", "incoming"] {
        dir.write("docs/types.dall", "_type req {\n}\n");
        dir.write("docs/documentall.toml", &format!("name = \"p\"\n\n[tests.{name}]\nkind = \"url\"\n"));
        assert!(codes(&dir).contains(&"E-PROFILE-INVALID".to_string()), "{name}");
    }
}

/// The documentation of this repository is held to what the tool offers: a
/// new test does not pass without its document. Reading again what changed can
/// wait: it is asked for before publishing.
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
    let json = parse_json(&dall(&docs, &["check", "--strict", "--allow-pending", "--json"]));
    let found: Vec<&Value> = json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["severity"] == "error" && !results.contains(&item["code"].as_str().unwrap()))
        .collect();
    assert!(found.is_empty(), "{found:#?}");
}

/// What the export says of the check of the only type.
fn answer(dir: &TempDir) -> (Value, Value) {
    let records = records(&export(&dir.path().join("docs")));
    let check = records.iter().find(|record| record["record"] == "check").unwrap();
    (check["state"].clone(), check["answers"][0]["status"].clone())
}

#[test]
fn evidence_that_nobody_looked_at_is_not_a_pass() {
    let dir = evidence("kind = \"command\"\ncommand = [\"false\"]", "a.rs");
    assert_eq!(answer(&dir), ("unchecked".into(), "unchecked".into()));
    let dir = evidence("kind = \"url\"", "https://ci.example/run/7");
    assert_eq!(answer(&dir), ("unchecked".into(), "unchecked".into()));
    for bad in ["https://", "https:///run", "https://x.test:port"] {
        document(&dir, &format!("req R {{\n  _test: \"{bad}\"\n}}\n"));
        assert!(codes(&dir).contains(&"E-TEST-INVALID".to_string()), "{bad}");
    }
}

#[test]
fn a_damaged_report_never_passes() {
    let dir = evidence("kind = \"lcov\"\npaths = [\"lcov.info\"]\nmin = 60", "src/a.rs");
    dir.write("docs/lcov.info", "SF:src/a.rs\nDA:1,1\nend_of_record\n");
    assert_eq!(answer(&dir), ("passes".into(), "met".into()));
    dir.write("docs/lcov.info", "SF:src/a.rs\nDA:1,1\nDA:broken\nend_of_record\n");
    let mut found = codes(&dir);
    found.sort();
    assert_eq!(found, ["W-TEST-NO-RESULT", "W-TEST-REPORT"]);
    assert_eq!(answer(&dir), ("fails".into(), "failed".into()));
}

#[cfg(unix)]
#[test]
fn only_the_programs_of_what_is_asked_for_run() {
    let dir = evidence("kind = \"command\"\ncommand = [\"sh\", \"-c\", \"echo $0 >> ran\"]", "a.rs");
    let root = dir.path().join("docs");
    write_doc(&dir, "docs/other/S.dall", "req S {\n  _test: \"b.rs\"\n}\n");
    let ran = || {
        let text = std::fs::read_to_string(root.join("ran")).unwrap_or_default();
        let _ = std::fs::remove_file(root.join("ran"));
        text
    };
    dall(&root, &["check", "--run", "R.dall"]);
    assert_eq!(ran(), "a.rs\n");
    dall(&root, &["check", "--run", "other"]);
    assert_eq!(ran(), "b.rs\n");
    dall(&root, &["check", "--run"]);
    assert_eq!(ran(), "a.rs\nb.rs\n");
}

#[test]
fn a_time_that_no_program_can_take_is_refused() {
    let dir = evidence("kind = \"command\"\ncommand = [\"true\"]\ntimeout = 86400", "target");
    let config = dir.read("docs/documentall.toml");
    dir.write("docs/documentall.toml", &config.replace("86400", "9223372036854775807"));
    let output = dall(&dir.path().join("docs"), &["check", "--run", "--json"]);
    assert_eq!(exit_code(&output), 1);
    let found = parse_json(&output);
    assert_eq!(found["diagnostics"][0]["code"], "E-PROFILE-INVALID", "{found}");
    assert!(found["diagnostics"][0]["message"].as_str().unwrap().contains("timeout"), "{found}");
}

#[test]
fn trace_and_export_tell_the_same_checks_that_fail() {
    let dir = evidence("kind = \"junit\"\npaths = [\"report.xml\"]", "s::works");
    dir.write("docs/report.xml", "<testsuite name=\"s\"><testcase name=\"works\"><failure/></testcase></testsuite>");
    let root = dir.path().join("docs");
    let trace = |args: &[&str]| parse_json(&dall(&root, args));
    let exported = records(&export(&root));
    let gaps: Vec<&Value> = exported.iter().filter(|record| record["record"] == "gap").collect();
    let checks: Vec<&Value> = exported.iter().filter(|record| record["record"] == "check").collect();
    assert_eq!((gaps.len(), &checks[0]["state"]), (1, &Value::from("fails")), "{exported:?}");
    for (args, severity) in [(&["trace", "--json"][..], "warning"), (&["trace", "--strict", "--json"], "error")] {
        let found = trace(args);
        let told = found["data"]["gaps"].as_array().unwrap();
        assert_eq!(told.len(), 1, "{found}");
        assert_eq!((&told[0]["code"], &told[0]["severity"]), (&Value::from("W-TEST-FAILED"), &Value::from(severity)));
        assert_eq!(told[0]["message"], gaps[0]["message"]);
        let same = found["diagnostics"].as_array().unwrap().iter().find(|item| item["code"] == "W-TEST-FAILED").unwrap();
        assert_eq!(same["severity"], severity);
    }
}
