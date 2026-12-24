//! Output selection: JSON envelope, per-command human rendering and exit code.

use serde_json::Value;

use crate::app::Outcome;
use crate::contract;

use super::render::{human_print_node, human_print_refs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Check,
    Get,
    Refs,
    Impact,
    Context,
    Trace,
    Sources,
    Schema,
    Fmt,
    Apply,
    Ack,
    Export,
    View,
}

pub(super) fn finish(json: bool, view: View, outcome: Outcome) -> i32 {
    let Outcome {
        ok,
        data,
        diagnostics,
        revision,
        exit,
        plain_error,
    } = outcome;
    let code = exit.code();

    if let Some(message) = plain_error {
        if json {
            contract::output_json(false, Value::Null, &diagnostics, revision.as_deref());
        } else {
            eprintln!("error: {message}");
        }
        return code;
    }

    if json {
        contract::output_json(ok, data, &diagnostics, revision.as_deref());
        return code;
    }

    match view {
        View::Check => {
            contract::print_diagnostics(&diagnostics);
            if data.get("errors").is_some() {
                let status = if ok { "OK" } else { "FAILED" };
                println!(
                    "{status}: {} nodes, {} files, {} typed refs, {} errors, {} warnings",
                    data["nodes"],
                    data["files"],
                    data["typed_refs"],
                    data["errors"],
                    data["warnings"]
                );
            }
        }
        View::Get => {
            if ok {
                human_print_node(&data);
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Refs => {
            if ok {
                human_print_refs(&data);
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Impact => {
            if ok {
                if let Some(dependents) = data["dependents"].as_array() {
                    if dependents.is_empty() {
                        println!("no dependents");
                    } else {
                        for item in dependents {
                            let via_field = item["via_field"].as_str().unwrap_or("");
                            let mention = item["mention"].as_bool().unwrap_or(false);
                            println!(
                                "{} ({}) distancia={} via_field={}{}",
                                item["id"].as_str().unwrap_or(""),
                                item["kind"].as_str().unwrap_or(""),
                                item["distance"],
                                via_field,
                                if mention { " (mention)" } else { "" }
                            );
                        }
                    }
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Context => {
            if ok {
                let text = data["text"].as_str().unwrap_or("");
                print!("{text}");
                if data["incomplete"].as_bool().unwrap_or(false) {
                    let omitted: Vec<&str> = data["omitted"]
                        .as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    println!("[incomplete; omitted: {}]", omitted.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Trace => {
            contract::print_diagnostics(&diagnostics);
            if let Some(gaps) = data.get("gaps").and_then(Value::as_array) {
                if gaps.is_empty() {
                    println!("no coverage gaps");
                }
            }
        }
        View::Sources => {
            contract::print_diagnostics(&diagnostics);
            if let Some(sources) = data.get("sources").and_then(Value::as_array) {
                if sources.is_empty() {
                    println!("no external sources");
                } else {
                    for source in sources {
                        println!(
                            "{}  {}  {}",
                            source["id"].as_str().unwrap_or(""),
                            source["status"].as_str().unwrap_or(""),
                            source["url"].as_str().unwrap_or("-")
                        );
                    }
                }
            }
        }
        View::Schema => {
            if ok {
                println!("{}", contract::pretty_json(&data));
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Fmt => {
            contract::print_diagnostics(&diagnostics);
            if let Some(diff) = data.get("diff").and_then(Value::as_str) {
                if !diff.is_empty() {
                    print!("{diff}");
                    if !diff.ends_with('\n') {
                        println!();
                    }
                }
            }
            let changed: Vec<&str> = data
                .get("changed_files")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mode = data.get("mode").and_then(Value::as_str).unwrap_or("");
            if mode == "check" {
                if changed.is_empty() {
                    println!("canonical");
                } else {
                    println!("not canonical: {}", changed.join(", "));
                }
            } else if changed.is_empty() {
                println!("already canonical");
            } else {
                println!("written: {}", changed.join(", "));
            }
        }
        View::Apply => {
            if ok {
                if let Some(diff) = data.get("diff").and_then(Value::as_str) {
                    if !diff.is_empty() {
                        print!("{diff}");
                        if !diff.ends_with('\n') {
                            println!();
                        }
                    }
                }
                contract::print_diagnostics(&diagnostics);
                let changed: Vec<&str> = data
                    .get("changed_files")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let pending_ids = |key: &str| -> Vec<&str> {
                    data.get(key)
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|entry| entry["id"].as_str())
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let stale = pending_ids("stale_acks");
                let needed = pending_ids("ack_needed");
                if !stale.is_empty() || !needed.is_empty() {
                    println!(
                        "pending acknowledgements: stale [{}] missing [{}] (run `dall ack <ID> --at <subtree_hash>`)",
                        stale.join(", "),
                        needed.join(", ")
                    );
                }
                let dry_run = data
                    .get("dry_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if dry_run {
                    if changed.is_empty() {
                        println!("not written (dry-run; no changes)");
                    } else {
                        println!("not written (dry-run): {}", changed.join(", "));
                    }
                } else if changed.is_empty() {
                    println!("written: (no changes)");
                } else {
                    println!("written: {}", changed.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Export => {
            if let Some(content) = data.get("content").and_then(Value::as_str) {
                use std::io::Write;
                // A closed pipe (`export --jsonl | head`) is not an error.
                let _ = std::io::stdout().write_all(content.as_bytes());
            } else if let Some(path) = data.get("path").and_then(Value::as_str) {
                println!("written: {path} ({} bytes)", data["bytes"]);
                for asset in data["copied_assets"].as_array().into_iter().flatten() {
                    println!("copied asset: {}", asset.as_str().unwrap_or(""));
                }
            } else {
                // stdout is reserved for records, so a pipe never reads prose.
                for diagnostic in &diagnostics {
                    eprintln!("{}", contract::format_diagnostic(diagnostic));
                }
            }
        }
        View::View => contract::print_diagnostics(&diagnostics),
        View::Ack => {
            if ok {
                if let Some(diff) = data.get("diff").and_then(Value::as_str) {
                    if !diff.is_empty() {
                        print!("{diff}");
                        if !diff.ends_with('\n') {
                            println!();
                        }
                    }
                }
                contract::print_diagnostics(&diagnostics);
                let acked = data
                    .get("acked")
                    .and_then(Value::as_array)
                    .map(|items| items.len())
                    .unwrap_or(0);
                let changed: Vec<&str> = data
                    .get("changed_files")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let dry_run = data
                    .get("dry_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if dry_run {
                    println!(
                        "not written (dry-run): {acked} acknowledged; changed: {}",
                        if changed.is_empty() {
                            "(none)".to_string()
                        } else {
                            changed.join(", ")
                        }
                    );
                } else if changed.is_empty() {
                    println!("acknowledged: {acked} (already up to date)");
                } else {
                    println!("acknowledged: {acked}; written: {}", changed.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
    }
    code
}
