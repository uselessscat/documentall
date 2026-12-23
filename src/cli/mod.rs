//! Inbound CLI adapter: clap-based argument parsing, human rendering, JSON
//! envelope/diagnostic output and exit-code translation.

use std::path::PathBuf;

use clap::{ColorChoice, Parser, Subcommand};
use serde_json::{json, Value};

use crate::app::{self, Outcome};
use crate::contract;
use crate::domain::model::Diagnostic;

const VERSION: &str = contract::VERSION;

const HELP_TEMPLATE: &str = "{name} {version} — structured, verifiable documentation\n\
\n\
{usage-heading} {usage}\n\
\n\
Commands:\n\
{subcommands}\n\
\n\
Options:\n\
{options}\n\
\n\
If --as-of is omitted, the current UTC date is used. --ops paths are confined to the root.\n\
Exit codes: 0 success, 1 domain rejection, 2 usage/IO error.";

#[derive(Debug, Parser)]
#[command(
    name = "documentall",
    version = env!("CARGO_PKG_VERSION"),
    about = "structured, verifiable documentation",
    disable_help_subcommand = true,
    propagate_version = true,
    color = ColorChoice::Never,
    help_template = HELP_TEMPLATE
)]
struct Cli {
    /// Uniform JSON envelope on stdout (includes project revision)
    #[arg(long, global = true)]
    json: bool,

    /// Project root (defaults to current directory)
    #[arg(long, value_name = "DIR", global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate profile, syntax, links, sources and coverage
    Check {
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Show a node (fields, children, nid, hash, span, sources)
    Get {
        #[arg(value_name = "ID")]
        id: String,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Outgoing, incoming/inverse references, mentions and sources
    Refs {
        #[arg(value_name = "ID")]
        id: String,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Nodes dependent via references and mentions
    Impact {
        #[arg(value_name = "ID")]
        id: String,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Minimal deterministic node context
    Context {
        #[arg(value_name = "ID")]
        id: String,
        /// Maximum output size in bytes
        #[arg(long, value_name = "N")]
        max_bytes: Option<usize>,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Profile coverage gaps
    Trace {
        /// Report coverage gaps (required)
        #[arg(long)]
        gaps: bool,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// External sources and their derived status
    Sources {
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Profile schema (types, fields, roles, coverage)
    Schema,
    /// Apply surgical JSON operations by ID
    Apply {
        /// Preview changes without writing
        #[arg(long)]
        dry_run: bool,
        /// Write changes atomically
        #[arg(long)]
        write: bool,
        /// Operations JSON file (or - for stdin)
        #[arg(long, value_name = "FILE|-")]
        ops: Option<String>,
        /// Require the current project revision to match HASH
        #[arg(long, value_name = "HASH")]
        expect_revision: Option<String>,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
}

fn usage_error(json: bool, message: impl AsRef<str>) -> i32 {
    let message = message.as_ref();
    if json {
        let diagnostic = Diagnostic::error("E-USAGE", message, "");
        contract::output_json(false, Value::Null, &[diagnostic], None);
    } else {
        eprintln!("error: {message}");
    }
    2
}

fn io_error(json: bool, message: impl AsRef<str>) -> i32 {
    let message = message.as_ref();
    if json {
        let diagnostic = Diagnostic::error("E-IO", message, "");
        contract::output_json(false, Value::Null, &[diagnostic], None);
    } else {
        eprintln!("error: {message}");
    }
    2
}

fn print_text(text: &str) {
    print!("{text}");
    if !text.ends_with('\n') {
        println!();
    }
}

fn clap_message(err: &clap::Error) -> String {
    let rendered = err.to_string();
    let mut lines = rendered.lines();
    let first_line = lines.next().unwrap_or("invalid arguments").trim();
    let mut message = first_line
        .strip_prefix("error: ")
        .unwrap_or(first_line)
        .to_string();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        message.push(' ');
        message.push_str(line);
    }
    message
}

fn handle_parse_error(err: clap::Error, json_mode: bool) -> i32 {
    use clap::error::ErrorKind;
    match err.kind() {
        ErrorKind::DisplayHelp => {
            let text = err.to_string();
            if json_mode {
                contract::output_json(true, json!({ "help": text }), &[], None);
            } else {
                print_text(&text);
            }
            0
        }
        ErrorKind::DisplayVersion => {
            let text = err.to_string();
            if json_mode {
                contract::output_json(true, json!({ "version": VERSION }), &[], None);
            } else {
                print_text(&text);
            }
            0
        }
        _ => {
            let message = clap_message(&err);
            if json_mode {
                let diagnostic = Diagnostic::error("E-USAGE", &message, "");
                contract::output_json(false, Value::Null, &[diagnostic], None);
            } else {
                let text = err.to_string();
                eprint!("{text}");
                if !text.ends_with('\n') {
                    eprintln!();
                }
            }
            2
        }
    }
}

fn human_print_node(data: &Value) {
    let Some(node) = data.get("node") else {
        println!("{}", data);
        return;
    };
    println!(
        "{} ({})  nid={}  hash={}",
        node["id"].as_str().unwrap_or(""),
        node["kind"].as_str().unwrap_or(""),
        node["nid"].as_str().unwrap_or(""),
        node["hash"].as_str().unwrap_or("")
    );
    println!(
        "file: {}  span: {}..{}",
        node["file"].as_str().unwrap_or(""),
        node["span"]["start"],
        node["span"]["end"]
    );
    if let Some(parent) = node["parent"].as_str() {
        println!("parent: {parent}");
    }
    if let Some(fields) = node["fields"].as_array() {
        for field in fields {
            println!(
                "  {} ({}): {}",
                field["key"].as_str().unwrap_or(""),
                field["value_kind"].as_str().unwrap_or(""),
                field["value"].as_str().unwrap_or("")
            );
        }
    }
    if let Some(children) = node["children"].as_array() {
        if !children.is_empty() {
            let ids: Vec<&str> = children.iter().filter_map(|c| c.as_str()).collect();
            println!("children: {}", ids.join(", "));
        }
    }
    if let Some(sources) = data["sources"].as_array() {
        for source in sources {
            println!(
                "source: {} ({})",
                source["id"].as_str().unwrap_or(""),
                source["status"].as_str().unwrap_or("")
            );
        }
    }
}

fn human_print_refs(data: &Value) {
    if let Some(outgoing) = data["outgoing"].as_array() {
        if !outgoing.is_empty() {
            println!("outgoing:");
            for item in outgoing {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                println!(
                    "  {}: @{}{}",
                    item["field"].as_str().unwrap_or(""),
                    item["target"].as_str().unwrap_or(""),
                    role
                );
            }
        }
    }
    if let Some(incoming) = data["incoming"].as_array() {
        if !incoming.is_empty() {
            println!("incoming:");
            for item in incoming {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                println!(
                    "  {} .{}{}",
                    item["from"].as_str().unwrap_or(""),
                    item["field"].as_str().unwrap_or(""),
                    role
                );
            }
        }
    }
    if let Some(mentions) = data["mentions"].as_array() {
        if !mentions.is_empty() {
            println!("mentions:");
            for item in mentions {
                println!(
                    "  {} .{}: @{}",
                    item["node"].as_str().unwrap_or(""),
                    item["field"].as_str().unwrap_or(""),
                    item["target"].as_str().unwrap_or("")
                );
            }
        }
    }
    if let Some(sources) = data["sources"].as_array() {
        if !sources.is_empty() {
            println!("sources:");
            for item in sources {
                println!(
                    "  {} ({})",
                    item["id"].as_str().unwrap_or(""),
                    item["status"].as_str().unwrap_or("")
                );
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Check,
    Get,
    Refs,
    Impact,
    Context,
    Trace,
    Sources,
    Schema,
    Apply,
}

fn finish(json: bool, view: View, outcome: Outcome) -> i32 {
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
    }
    code
}

pub fn run() -> i32 {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // clap does not expose the global `--json` flag on help/version/parse
    // errors, so pre-scan argv to honor it in any position.
    let json_hint = raw.iter().any(|arg| arg == "--json");

    let cli = match Cli::try_parse_from(std::iter::once("documentall".to_string()).chain(raw)) {
        Ok(cli) => cli,
        Err(err) => return handle_parse_error(err, json_hint),
    };

    let json_mode = cli.json;
    let Some(command) = cli.command else {
        return usage_error(json_mode, "missing command (use --help to see help)");
    };

    let root_explicit = cli.root.is_some();
    let base_root = match cli.root {
        Some(value) => value,
        None => match std::env::current_dir() {
            Ok(dir) => dir,
            Err(err) => {
                return io_error(json_mode, format!("Could not get current directory: {err}"))
            }
        },
    };

    match command {
        Command::Check { paths, as_of } => {
            let outcome = app::check(&base_root, root_explicit, &paths, as_of.as_deref());
            finish(json_mode, View::Check, outcome)
        }
        Command::Get { id, as_of } => {
            let outcome = app::get(&base_root, &id, as_of.as_deref());
            finish(json_mode, View::Get, outcome)
        }
        Command::Refs { id, as_of } => {
            let outcome = app::refs(&base_root, &id, as_of.as_deref());
            finish(json_mode, View::Refs, outcome)
        }
        Command::Impact { id, as_of } => {
            let outcome = app::impact(&base_root, &id, as_of.as_deref());
            finish(json_mode, View::Impact, outcome)
        }
        Command::Context {
            id,
            max_bytes,
            as_of,
        } => {
            let outcome = app::context(&base_root, &id, max_bytes, as_of.as_deref());
            finish(json_mode, View::Context, outcome)
        }
        Command::Trace { gaps, as_of } => {
            if !gaps {
                return usage_error(json_mode, "trace requires --gaps");
            }
            let outcome = app::trace(&base_root, as_of.as_deref());
            finish(json_mode, View::Trace, outcome)
        }
        Command::Sources { as_of } => {
            let outcome = app::sources(&base_root, as_of.as_deref());
            finish(json_mode, View::Sources, outcome)
        }
        Command::Schema => {
            let outcome = app::schema(&base_root);
            finish(json_mode, View::Schema, outcome)
        }
        Command::Apply {
            dry_run,
            write,
            ops,
            expect_revision,
            as_of,
        } => {
            if dry_run == write {
                return usage_error(
                    json_mode,
                    "apply requires exactly one of --dry-run or --write",
                );
            }
            let outcome = app::apply(
                &base_root,
                write,
                ops.as_deref(),
                expect_revision.as_deref(),
                as_of.as_deref(),
            );
            finish(json_mode, View::Apply, outcome)
        }
    }
}
