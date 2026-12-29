use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::time::{Duration, Instant};

use crate::common::{
    exit_code,    dall, dall_ok, export, node, project_dir, records, repo, write_doc, TempDir,
};
use serde_json::{json, Value};

/// `UPDATE_GOLDEN=1 cargo test --test cli export` rewrites the files. Any
/// difference is a change for whoever reads the export.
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
    assert_eq!(records[1]["record"], "profile");
    let count = |kind: &str| records.iter().filter(|r| r["record"] == kind).count();
    let counts = &records[0]["counts"];
    assert_eq!(counts["nodes"], count("node"));
    assert_eq!(counts["relations"], count("relation"));
    assert_eq!(counts["diagnostics"], count("diagnostic"));
    assert_eq!(counts["gaps"], count("gap"));
    assert_eq!(counts["checks"], count("check"));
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
fn fields_of_a_type_keep_the_order_in_which_they_were_declared() {
    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"p\"\n");
    let field = |name: &str| format!("  _field {name} {{\n    kind: string\n  }}\n");
    let base = format!("_type base {{\n{}\n{}}}\n", field("zeta"), field("alpha"));
    let own = format!("_type own + base {{\n{}\n{}}}\n", field("omega"), field("beta"));
    dir.write("types.dall", &format!("{base}\n{own}"));
    let text = export(dir.path());
    let own = &text[text.find("\"own\":").unwrap()..];
    let places: Vec<usize> = ["zeta", "alpha", "omega", "beta"].iter().map(|name| own.find(&format!("\"{name}\":")).unwrap()).collect();
    assert!(places.is_sorted(), "{own}");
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
fn out_writes_the_same_bytes_and_refuses_model_files() {
    let copy = TempDir::copy_of("library");
    let out = TempDir::empty();
    let file = out.path().join("model.jsonl");
    let args = ["export", "--out"];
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
        serde_json::from_str(&dall_ok(&library, &["--json", "export"])).unwrap();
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
    let output = dall(copy.path(), &["export"]);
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
    for file in ["index.html", "app.js", "app.css", "data.js", "export.jsonl"] {
        assert!(dir.join(file).is_file(), "missing {file}");
    }
    let html = fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(!html.contains("<script>alert(1)"));
    assert!(!html.contains("__DALL_EXPORT__") && !html.contains("__DALL_ASSETS__"));
    assert!(html.contains("connect-src 'none'"));
    assert!(html.contains("src=\"./data.js\"") && html.contains("src=\"./app.js\""));
    assert!(html.contains("href=\"./app.css\"") && html.contains("href=\"./export.jsonl\""));
    assert_eq!(fs::read_to_string(dir.join("export.jsonl")).unwrap(), export(copy.path()));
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

/// A project with one document for each asset.
fn with_assets(paths: &[&str]) -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type doc {\n  _field file {\n    kind: asset\n  }\n}\n");
    for (index, path) in paths.iter().enumerate() {
        project.write(path, path);
        write_doc(&project, &format!("D{index}.dall"), &format!("doc D{index} {{\n  file: \"{path}\"\n}}\n"));
    }
    project
}

#[test]
fn html_export_keeps_assets_with_similar_paths_apart() {
    let paths = ["assets/data/x.txt", "assets/report.txt", "data", "report.txt"];
    let project = with_assets(&paths);
    let out = TempDir::empty();
    dall_ok(project.path(), &["export", "--html", out.path().to_str().unwrap()]);
    let data = out.read("data.js");
    for path in paths {
        assert_eq!(out.read(&format!("assets/{path}")), path);
        assert!(data.contains(&format!("\\\"{path}\\\":\\\"assets/{path}\\\"")), "{path}");
    }
}

#[test]
fn markdown_assets_are_collected_relative_to_the_node_file() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type doc {\n  _field body {\n    kind: prose\n  }\n}\n",
    );
    project.write("docs/_assets/pic.svg", "<svg/>");
    project.write("docs/_assets/file.txt", "file");
    write_doc(
        &project,
        "docs/D.dall",
        "doc D {\n  body: ```\n![Pic](_assets/pic.svg)\n\n[Download](./_assets/file.txt#part)\n\n`[Ignored](_assets/missing.txt)`\n```\n}\n",
    );
    let out = TempDir::empty();
    dall_ok(project.path(), &["export", "--html", out.path().to_str().unwrap()]);
    assert_eq!(out.read("assets/docs/_assets/pic.svg"), "<svg/>");
    assert_eq!(out.read("assets/docs/_assets/file.txt"), "file");
    let data = out.read("data.js");
    assert!(data.contains("\\\"docs/_assets/pic.svg\\\":\\\"assets/docs/_assets/pic.svg\\\""));
    assert!(!data.contains("assets/docs/_assets/missing.txt"));
    let nodes = records(&export(project.path()));
    let node = nodes.iter().find(|record| record["id"] == "D").unwrap();
    let assets = node["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0]["path"], "docs/_assets/pic.svg");
    assert_eq!(assets[0]["url"], "asset/docs/_assets/pic.svg");
    assert_eq!(assets[0]["media_type"], "image/svg+xml");
}

#[test]
fn markdown_assets_are_found_around_code_and_by_reference() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type doc {\n  _field body {\n    kind: prose\n  }\n}\n");
    let found = ["after", "line", "loose", "full", "short", "angle"];
    let ignored = ["fenced", "tilde", "span", "unused"];
    for name in found.iter().chain(&ignored) {
        project.write(&format!("{name}.txt"), name);
    }
    write_doc(
        &project,
        "D.dall",
        "doc D {\n  body: `````\n```bash\n[a](fenced.txt)\n```\n\n[b](after.txt)\n\n\
         ~~~\n[c](tilde.txt)\n```\n~~~\n\n```x``` [d](line.txt)\n\nA loose ` and [e](loose.txt)\n\n\
         `[f](span.txt)` [Full][One  Label] [short] ![Angle][]\n\n\
         [one label]: full.txt \"Title\"\n[short]: short.txt\n[angle]: <angle.txt>\n[unused]: unused.txt\n\n\
         ```\nnever closed\n`````\n}\n",
    );
    let nodes = records(&export(project.path()));
    let node = nodes.iter().find(|record| record["id"] == "D").unwrap();
    let mut paths: Vec<&str> =
        node["assets"].as_array().unwrap().iter().map(|asset| asset["path"].as_str().unwrap()).collect();
    paths.sort_unstable();
    let mut expected = found.map(|name| format!("{name}.txt"));
    expected.sort_unstable();
    assert_eq!(paths, expected);
}

#[test]
fn html_export_that_fails_leaves_the_previous_one() {
    let project = with_assets(&["a.txt", "b.txt"]);
    let out = TempDir::empty();
    let args = ["export", "--html", out.path().to_str().unwrap()];
    dall_ok(project.path(), &args);
    let entry = out.path().join("index.html");
    fs::write(&entry, "previous").unwrap();
    project.write("a.txt", "changed");
    // No file can take the place of a folder.
    fs::remove_file(out.path().join("data.js")).unwrap();
    fs::create_dir(out.path().join("data.js")).unwrap();

    let output = dall(project.path(), &args);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read_to_string(&entry).unwrap(), "previous");
    assert_eq!(out.read("assets/a.txt"), "a.txt");
    let mut names: Vec<_> = fs::read_dir(out.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["app.css", "app.js", "assets", "dall-export.sha256", "data.js", "export.jsonl", "index.html"]);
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
        serde_json::from_str(&dall_ok(project.path(), &["schema", "get", "--json"])).unwrap();
    for shown in [profile, &schema["data"]] {
        let types: Vec<&String> = shown["types"].as_object().unwrap().keys().collect();
        assert_eq!(types, ["note"]);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_never_a_success() {
    let project = TempDir::copy_of("library");
    for args in [&["export"][..], &["export", "--json"], &["check", "--json"], &["check"]] {
        let full = std::fs::File::options().write(true).open("/dev/full").unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_dall"))
            .arg("--root")
            .arg(project.path())
            .args(args)
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("could not write to stdout"), "{args:?}");
    }
}

#[test]
fn html_export_finds_every_asset_that_check_accepts() {
    let project = with_assets(&["report.txt"]);
    project.write("folder/keep.txt", "");
    write_doc(&project, "E.dall", "doc E {\n  file: \"folder/.././report.txt\"\n}\n");
    dall_ok(project.path(), &["check"]);
    let out = TempDir::empty();
    dall_ok(project.path(), &["export", "--html", out.path().to_str().unwrap()]);
    assert_eq!(out.read("assets/report.txt"), "report.txt");
    assert!(out.read("data.js").contains("\\\"folder/.././report.txt\\\":\\\"assets/report.txt\\\""));
    let nodes = records(&export(project.path()));
    let node = nodes.iter().find(|record| record["id"] == "E").unwrap();
    assert_eq!(node["assets"][0]["path"], "folder/.././report.txt");
    assert_eq!(node["assets"][0]["url"], "asset/report.txt");
}

#[test]
fn html_export_removes_only_what_it_wrote_and_no_longer_has() {
    let project = with_assets(&["a.txt", "deep/er/b.txt", "deep/c.txt"]);
    let out = TempDir::empty();
    let args = ["export", "--html", out.path().to_str().unwrap()];
    dall_ok(project.path(), &args);
    out.write("mine.txt", "mine");
    out.write("assets/a.txt", "edited by hand");
    for name in ["D0.dall", "D1.dall"] {
        fs::remove_file(project.path().join(name)).unwrap();
    }
    dall_ok(project.path(), &args);
    assert!(!out.path().join("assets/deep/er").exists() && !out.read("data.js").contains("b.txt"));
    assert_eq!(out.read("assets/deep/c.txt"), "deep/c.txt");
    assert_eq!((out.read("mine.txt").as_str(), out.read("assets/a.txt").as_str()), ("mine", "edited by hand"));

    // The record is only a file: it cannot name others outside the folder.
    let digest = "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881"; // "x"
    let outside = TempDir::empty();
    outside.write("x", "x");
    out.write("dall-export.sha256", &format!("{digest}  {}\n{digest}  ../x\nbroken\n", outside.path().join("x").display()));
    dall_ok(project.path(), &args);
    assert_eq!(outside.read("x"), "x");
}

#[test]
fn the_order_of_the_fields_is_the_same_in_every_output_and_after_formatting() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    let field = |name: &str| format!("  _field {name} {{\n    kind: string\n  }}\n");
    let types = format!(
        "_type beta {{\n{}\n{}}}\n\n_type alpha {{\n{}}}\n\n_type both + beta alpha {{\n{}}}\n",
        field("z"), field("b"), field("y"), field("a"),
    );
    project.write("types.dall", &types);
    let order = |fields: &serde_json::Value| {
        let mut names: Vec<_> = fields.as_object().unwrap().iter().map(|(name, field)| (field["position"].as_u64().unwrap(), name.clone())).collect();
        names.sort();
        names.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let look = || {
        let jsonl = export(project.path());
        let places: Vec<_> = ["\"y\":", "\"z\":", "\"b\":", "\"a\":"].iter().map(|name| {
            let both = &jsonl[jsonl.find("\"both\":").unwrap()..];
            both.find(name).unwrap()
        }).collect();
        assert!(places.is_sorted(), "{places:?}");
        let json: serde_json::Value = serde_json::from_str(&dall_ok(project.path(), &["export", "--json"])).unwrap();
        let schema: serde_json::Value = serde_json::from_str(&dall_ok(project.path(), &["schema", "get", "--json"])).unwrap();
        let of_type = |types: &serde_json::Value| order(&types["both"]["fields"]);
        assert_eq!(of_type(&json["data"]["records"][1]["types"]), ["y", "z", "b", "a"]);
        assert_eq!(of_type(&schema["data"]["types"]), ["y", "z", "b", "a"]);
    };
    look();
    dall_ok(project.path(), &["fmt", "--write"]);
    assert!(project.read("types.dall").contains("_type both + alpha beta {"));
    look();
}

#[cfg(unix)]
#[test]
fn an_output_that_cannot_be_completed_leaves_the_previous_one() {
    let dir = TempDir::empty();
    let out = dir.path().join("out/model.jsonl");
    let root = project_dir("demo");
    let args = ["export", "--out", out.to_str().unwrap()];
    dall_ok(&root, &args);
    let before = dir.read("out/model.jsonl");
    dir.write("out/model.jsonl", &format!("{before}previous\n"));
    // Files cannot grow beyond a few blocks, as in a full disk.
    let output = std::process::Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_dall"), "--root"])
        .arg(&root)
        .args(args)
        // The limit would also cut its coverage report, which then breaks the whole one.
        .env("LLVM_PROFILE_FILE", "/dev/null")
        .output()
        .unwrap();
    assert_eq!(exit_code(&output), 2, "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(dir.read("out/model.jsonl"), format!("{before}previous\n"));
    assert_eq!(std::fs::read_dir(dir.path().join("out")).unwrap().count(), 1);
    // Through a link, the file changes and the link stays.
    let link = dir.path().join("link.jsonl");
    std::os::unix::fs::symlink(&out, &link).unwrap();
    dall_ok(&root, &["export", "--out", link.to_str().unwrap()]);
    assert!(link.is_symlink());
    assert_eq!(dir.read("out/model.jsonl"), before);
}

#[test]
fn filters_leave_only_some_documents_and_what_is_said_of_them() {
    let root = project_dir("library");
    let filtered = |args: &[&str]| {
        let all: Vec<&str> = ["export"].iter().chain(args).copied().collect();
        records(&dall_ok(&root, &all))
    };
    let of = |records: &[Value], kind: &str, key: &str| -> Vec<String> {
        let wanted = records.iter().filter(|record| record["record"] == kind);
        wanted.map(|record| record[key].as_str().unwrap().to_string()).collect()
    };
    let some = filtered(&["--type", "_std::docs::fr"]);
    assert_eq!(of(&some, "node", "id"), ["FR-07"]);
    assert!(!of(&some, "relation", "from").is_empty());
    assert!(of(&some, "relation", "from").iter().all(|from| from == "FR-07"));
    assert_eq!(some[0]["filter"], json!({"type": ["_std::docs::fr"]}));
    assert_eq!((&some[0]["counts"]["nodes"], &some[0]["counts"]["files"]), (&json!(1), &json!(1)));
    let types: Vec<&String> = some[1]["types"].as_object().unwrap().keys().collect();
    assert_eq!(types, ["library::fr"], "only the types of those documents");
    assert_eq!(of(&some, "check", "type"), ["library::fr"]);

    let children = filtered(&["--parent", "FR-07", "--without", "title"]);
    assert_eq!(of(&children, "node", "id"), ["AC-LOAN-1", "AC-LOAN-2"]);
    assert!(filtered(&[])[0].get("filter").is_none());
    // Nothing is an answer; a name that does not exist is a mistake.
    assert!(of(&filtered(&["--id", "NOPE"]), "node", "id").is_empty());
    assert_eq!(exit_code(&dall(&root, &["export", "--type", "nope"])), 1);
    assert_eq!(exit_code(&dall(&root, &["export", "--html", "site", "--id", "FR-07"])), 2);
}
