//! Output selection: JSON envelope, per-command human rendering and exit code.

use serde_json::Value;

use crate::app::Outcome;
use crate::contract;

use super::render::{human_print_node, human_print_refs, human_print_search};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Check,
    Get,
    Search,
    Refs,
    Impact,
    Context,
    Trace,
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
                outln!(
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
        View::Search => {
            if ok {
                human_print_search(&data);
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
                        outln!("no dependents");
                    } else {
                        for item in dependents {
                            let via_field = item["via_field"].as_str().unwrap_or("");
                            let mention = item["mention"].as_bool().unwrap_or(false);
                            outln!(
                                "{} ({}) distance={} via_field={}{}",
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
                out!("{text}");
                if data["incomplete"].as_bool().unwrap_or(false) {
                    let omitted: Vec<&str> = data["omitted"]
                        .as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    outln!("[incomplete; omitted: {}]", omitted.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Trace => {
            contract::print_diagnostics(&diagnostics);
            if let Some(gaps) = data.get("gaps").and_then(Value::as_array) {
                if gaps.is_empty() {
                    outln!("every check is met");
                }
            }
        }
        View::Schema => {
            if ok {
                outln!("{}", contract::pretty_json(&data));
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Fmt => {
            contract::print_diagnostics(&diagnostics);
            if let Some(diff) = data.get("diff").and_then(Value::as_str) {
                if !diff.is_empty() {
                    out!("{diff}");
                    if !diff.ends_with('\n') {
                        outln!();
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
                    outln!("canonical");
                } else {
                    outln!("not canonical: {}", changed.join(", "));
                }
            } else if changed.is_empty() {
                outln!("already canonical");
            } else {
                outln!("written: {}", changed.join(", "));
            }
        }
        View::Apply => {
            if ok {
                if let Some(diff) = data.get("diff").and_then(Value::as_str) {
                    if !diff.is_empty() {
                        out!("{diff}");
                        if !diff.ends_with('\n') {
                            outln!();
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
                    outln!(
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
                        outln!("not written (dry-run; no changes)");
                    } else {
                        outln!("not written (dry-run): {}", changed.join(", "));
                    }
                } else if changed.is_empty() {
                    outln!("written: (no changes)");
                } else {
                    outln!("written: {}", changed.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
        View::Export => {
            if let Some(content) = data.get("content").and_then(Value::as_str) {
                out!("{content}");
            } else if let Some(path) = data.get("path").and_then(Value::as_str) {
                outln!("written: {path} ({} bytes)", data["bytes"]);
                for asset in data["copied_assets"].as_array().into_iter().flatten() {
                    outln!("copied asset: {}", asset.as_str().unwrap_or(""));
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
                        out!("{diff}");
                        if !diff.ends_with('\n') {
                            outln!();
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
                    outln!(
                        "not written (dry-run): {acked} acknowledged; changed: {}",
                        if changed.is_empty() {
                            "(none)".to_string()
                        } else {
                            changed.join(", ")
                        }
                    );
                } else if changed.is_empty() {
                    outln!("acknowledged: {acked} (already up to date)");
                } else {
                    outln!("acknowledged: {acked}; written: {}", changed.join(", "));
                }
            } else {
                contract::print_diagnostics(&diagnostics);
            }
        }
    }
    code
}
