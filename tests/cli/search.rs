//! `search`: what it finds, in which order, and how it is narrowed.

use std::fs;

use serde_json::Value;

use crate::common::{exit_code, parse_json, project_dir, repo, write_doc, TempDir};
use crate::support::*;

fn search(args: &[&str]) -> Value {
    let args = [&["search", "--json"], args].concat();
    let output = run(&project_dir("library"), &args);
    assert_eq!(exit_code(&output), 0, "args={args:?}");
    parse_json(&output)["data"].take()
}

fn ids(data: &Value) -> Vec<&str> {
    data["results"].as_array().unwrap().iter().map(|hit| hit["id"].as_str().unwrap()).collect()
}

/// The unit tests of the viewer read the same cases.
#[test]
fn search_answers_as_the_viewer() {
    let cases = fs::read_to_string(repo("tests/fixtures/search/library.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&cases).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let query = case["query"].as_str().unwrap();
        let data = search(&["--match", "related", "--limit", "100", query]);
        for level in ["exact", "fuzzy", "related"] {
            let found: Vec<&Value> =
                data["results"].as_array().unwrap().iter().filter(|hit| hit["match"] == level).map(|hit| &hit["id"]).collect();
            let expected: Vec<&Value> = case[level].as_array().unwrap().iter().collect();
            assert_eq!(found, expected, "{level} of {query:?}");
            assert_eq!(data["counts"][level], expected.len(), "{level} of {query:?}");
        }
    }
}

/// The viewer has the same cases in its own test.
#[test]
fn search_counts_the_letters_outside_the_basic_plane_as_the_viewer() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type doc {\n  _field title {\n    kind: string\n  }\n}\n");
    write_doc(&project, "D.dall", "doc D {\n  title: \"𐐀𐐁𐐂𐐃\"\n}\n");
    for (query, total) in [("𐐀𐐁𐐂𐐄", 1), ("𐐀𐐆𐐅𐐄", 0)] {
        let output = run(project.path(), &["search", "--json", query]);
        assert_eq!(parse_json(&output)["data"]["counts"]["fuzzy"], total, "{query}");
    }
}

#[test]
fn search_accepts_typos_and_tells_what_else_is_related() {
    let data = search(&["libary", "card"]);
    assert_eq!(ids(&data), ["FR-07"]);
    let hit = &data["results"][0];
    assert_eq!(hit["match"], "fuzzy");
    assert_eq!(hit["file"], "requirements/FR-07.dall");
    assert!(hit["title"].as_str().unwrap().contains("library card"));
    assert!(hit["snippet"].as_str().unwrap().contains("card"));
    assert_eq!(data["total"], 1);
    assert_eq!(data["truncated"], false);
    assert!(data["counts"]["related"].as_u64().unwrap() > 0);

    let data = search(&["loan", "--limit", "2"]);
    assert_eq!(ids(&data).len(), 2);
    assert_eq!(data["truncated"], true);

    let text = run(&project_dir("library"), &["search", "libary", "card"]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.starts_with("FR-07 (library::fr) requirements/FR-07.dall [fuzzy]\n"), "{text}");
    assert!(text.contains("(--match related)"), "{text}");
}

#[test]
fn search_is_narrowed_by_id_field_type_and_folder() {
    assert_eq!(ids(&search(&["card", "--id", "fr-*"])), ["FR-07"]);
    assert_eq!(ids(&search(&["--id", "*loan-?"])), Vec::<&str>::new());
    assert_eq!(ids(&search(&["--id", "ac-*1", "--id", "FR-07"])), ["FR-07", "AC-LOAN-1"]);
    assert_eq!(ids(&search(&["--id", "BOOK-*.*-2"])), ["BOOK-LOAN.ACTIVITY-2"]);

    let titles = search(&["card", "--field", "title"]);
    assert!(ids(&titles).contains(&"FR-07"));
    assert!(titles["results"].as_array().unwrap().iter().all(|hit| hit["field"] == "title"));
    // Its text has a loan, but not its ID.
    assert!(ids(&search(&["loan"])).contains(&"OBL-07"));
    assert!(!ids(&search(&["loan", "--field", "id"])).contains(&"OBL-07"));

    // `library::fr` is composed from the standard type.
    assert_eq!(ids(&search(&["--type", "_std::docs::fr"])), ["FR-07"]);
    assert_eq!(ids(&search(&["card", "--folder", "decisions"])), ["ADR-CARD-1", "ADR-CARD-2"]);
    assert_eq!(ids(&search(&["--parent", "fr-07"])), ["AC-LOAN-1", "AC-LOAN-2"]);
    assert_eq!(ids(&search(&["--parent", "BOOK-*", "--type", "_std::docs::kpi"])), ["BOOK-LOAN.METRIC-1"]);
    let untitled = search(&["--without", "title", "--type", "_std::docs::ac"]);
    assert_eq!(ids(&untitled), ["AC-LOAN-1", "AC-LOAN-2"]);
    assert_eq!(ids(&search(&["--without", "title", "--without", "statement", "--type", "_std::docs::ac"])), [""; 0]);
}

#[test]
fn search_refuses_what_it_cannot_look_for() {
    let project = TempDir::copy_of("library");
    for (args, code, name) in [
        (vec!["search", "--json"], 2, "E-USAGE"),
        (vec!["search", "x", "--match", "exact", "--json"], 2, "E-USAGE"),
        (vec!["search", "x", "--type", "nope", "--json"], 1, "E-TYPE-UNKNOWN"),
        (vec!["search", "x", "--field", "nope", "--json"], 1, "E-FIELD-UNKNOWN"),
        (vec!["search", "--without", "nope", "--json"], 1, "E-FIELD-UNKNOWN"),
        (vec!["search", "--type", "_std::docs::ac", "--without", "priority", "--json"], 1, "E-FIELD-UNKNOWN"),
    ] {
        let output = run(project.path(), &args);
        assert_eq!(exit_code(&output), code, "args={args:?}");
        assert_eq!(parse_json(&output)["diagnostics"][0]["code"], name, "args={args:?}");
    }
}
