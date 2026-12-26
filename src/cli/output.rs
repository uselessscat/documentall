//! Output selection: JSON envelope, per-command human rendering and exit code.

use serde_json::Value;

use crate::app::{ExitPolicy, Outcome};
use crate::contract;
use crate::domain::model::Diagnostic;
use crate::operations::findings::Counts;
use crate::operations::validate::E_HASH_MISMATCH;

use super::render::{human_print_node, human_print_refs, human_print_search};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Check,
    Summary,
    Get,
    Search,
    Refs,
    Impact,
    Context,
    Trace,
    Schema,
    Types,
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
        omitted,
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
        let envelope = contract::envelope(ok, data, &diagnostics, revision.as_deref());
        contract::print_json(&contract::with_omitted(envelope, &omitted));
        return code;
    }

    match view {
        View::Summary | View::Check => {
            contract::print_diagnostics(&diagnostics);
            for (code, times) in &omitted {
                outln!("{times} {code}");
            }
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
        View::Types => {
            if ok {
                for (name, label) in data["types"].as_object().into_iter().flatten() {
                    match label.as_str() {
                        Some(label) => outln!("{name}  {label}"),
                        None => outln!("{name}"),
                    }
                }
            } else {
                contract::print_diagnostics(&diagnostics);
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
                print_pending(&data);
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
                if let Some(migrated) = data["migrated"].as_u64() {
                    print_migration(&data, migrated);
                    return code;
                }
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
    let reads = matches!(view, View::Get | View::Search | View::Refs | View::Impact | View::Context);
    if reads && ok {
        print_edited_by_hand(&diagnostics, &omitted);
    } else if !matches!(view, View::Check | View::Summary | View::Export) && !omitted.is_empty() {
        let counts: Vec<String> = omitted.iter().map(|(code, times)| format!("{times} {code}")).collect();
        outln!("not shown, already there: {} (`dall check` lists them)", counts.join(", "));
    }
    code
}

/// A read answers with what the file says, so it warns if nobody validated it.
fn print_edited_by_hand(diagnostics: &[Diagnostic], omitted: &Counts) {
    let by_hand: Vec<Diagnostic> =
        diagnostics.iter().filter(|diagnostic| ExitPolicy::is_edited_by_hand(diagnostic)).cloned().collect();
    if !by_hand.is_empty() {
        outln!();
        contract::print_diagnostics(&by_hand);
    }
    if let Some(others) = omitted.get(E_HASH_MISMATCH) {
        outln!("warning: {others} other node(s) were edited without dall, which blocks every edit: see `dall check`");
    }
}

/// Some IDs of a list that can have thousands.
fn some_ids<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    const SHOWN: usize = 20;
    let ids: Vec<&str> = ids.collect();
    let shown = ids[..ids.len().min(SHOWN)].join(", ");
    match ids.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// Reviews that a change asks for.
fn print_pending(data: &Value) {
    let entries = |key: &str| data[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let (moved, stale): (Vec<&Value>, Vec<&Value>) =
        entries("stale_acks").iter().partition(|entry| entry["cause"] == "move");
    let groups = [
        ("stale", stale),
        ("stale only because of the move", moved),
        ("missing", entries("ack_needed").iter().collect()),
    ];
    for (what, group) in groups.into_iter().filter(|(_, group)| !group.is_empty()) {
        let ids = some_ids(group.iter().filter_map(|entry| entry["id"].as_str()));
        outln!("pending acknowledgements, {what} ({}): {ids}", group.len());
    }
    let (unmet, stale): (Vec<&Value>, Vec<&Value>) = entries("to_migrate")
        .iter()
        .partition(|group| group["code"].as_str().is_some_and(|code| code.contains("-CHECK-")));
    for (title, groups) in [
        ("left as W-TYPE-STALE, to change with `dall apply`:", stale),
        ("checks that documents do not meet:", unmet),
    ] {
        if !groups.is_empty() {
            outln!("{title}");
        }
        for group in groups {
            let nodes = group["nodes"].as_array().map(Vec::as_slice).unwrap_or_default();
            let field = group["field"].as_str().map_or(String::new(), |field| format!(".{field}"));
            outln!(
                "  {}{field} ({}): {} ({}, {})",
                group["type"].as_str().unwrap_or(""),
                nodes.len(),
                some_ids(nodes.iter().filter_map(Value::as_str)),
                group["code"].as_str().unwrap_or(""),
                group["example"].as_str().unwrap_or("")
            );
        }
    }
    if let Some(kept) = data["kept_acks"].as_u64().filter(|kept| *kept > 0) {
        outln!("acknowledgements kept, only names changed: {kept}");
    }
}

fn print_migration(data: &Value, migrated: u64) {
    let skipped = data["skipped"].as_array().map(Vec::as_slice).unwrap_or_default();
    for skip in skipped {
        let mentions: Vec<String> =
            skip["unresolved"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|id| format!("@{id}")).collect();
        outln!(
            "skipped {}: {} is not a node; correct it, or repeat with --as-text if it is only text",
            skip["id"].as_str().unwrap_or(""),
            mentions.join(", ")
        );
    }
    let files = data["changed_files"].as_array().map_or(0, Vec::len);
    let written = if data["dry_run"] == true { "not written (dry-run)" } else { "written" };
    outln!("acknowledgements migrated: {migrated}; skipped: {}; {written}: {files} file(s)", skipped.len());
}
