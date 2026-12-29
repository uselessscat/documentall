//! Inbound CLI adapter: clap-based argument parsing, human rendering, JSON
//! envelope/diagnostic output and exit-code translation.
//!
//! The module is split by concern:
//! - `args.rs`: clap arguments, subcommands and help template.
//! - `errors.rs`: usage/IO errors and clap parse-error handling.
//! - `render.rs`: human-readable node and reference views.
//! - `output.rs`: JSON envelope vs. human output selection and exit codes.

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::Path;

use clap::Parser;

use crate::adapters::http::open_browser;
use crate::app::{self, EditScope, Source};
use crate::contract;
use crate::operations::search::Request;

mod args;
mod errors;
mod output;
mod render;

use args::{ApplyArgs, Cli, Command, ReviewAction, SchemaAction};
use errors::{handle_parse_error, io_error, usage_error};
use output::{finish, View};

const VERSION: &str = contract::VERSION;

pub fn run() -> i32 {
    let raw: Vec<OsString> = std::env::args_os().skip(1).collect();
    // clap does not expose the global `--json` flag on help/version/parse
    // errors, so pre-scan argv to honor it in any position.
    let json_hint = raw.iter().any(|arg| arg == "--json");

    let cli = match Cli::try_parse_from(std::iter::once("dall".into()).chain(raw)) {
        Ok(cli) => cli,
        Err(err) => return handle_parse_error(err, json_hint),
    };

    let json_mode = cli.json;
    let strict = cli.strict;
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

    let source = match cli.from {
        Some(_) if !command.reads_exports() => {
            return usage_error(
                json_mode,
                "--from only reads: use it with get, search, refs, impact, context, trace, schema list, schema get, review list or review explain",
            )
        }
        Some(file) => Source::Export(file),
        None => Source::Folder(base_root.clone()),
    };

    match command {
        Command::Check { paths, run, summary, allow_pending } => {
            let outcome = app::check(&base_root, root_explicit, &paths, strict, run, summary, allow_pending);
            finish(json_mode, if summary { View::Summary } else { View::Check }, outcome)
        }
        Command::Get { id } => {
            let outcome = app::get(&source, &id);
            finish(json_mode, View::Get, outcome)
        }
        Command::Search { query, level, field, filter, limit } => {
            let request = Request {
                query: query.join(" "),
                filter: filter.into(),
                fields: field,
                upto: level.into(),
                limit,
            };
            let outcome = app::search(&source, &request);
            finish(json_mode, View::Search, outcome)
        }
        Command::Refs { id } => {
            let outcome = app::refs(&source, &id);
            finish(json_mode, View::Refs, outcome)
        }
        Command::Impact { id } => {
            let outcome = app::impact(&source, &id);
            finish(json_mode, View::Impact, outcome)
        }
        Command::Context {
            id,
            max_bytes,
        } => {
            let outcome = app::context(&source, &id, max_bytes);
            finish(json_mode, View::Context, outcome)
        }
        Command::Trace => {
            let outcome = app::trace(&source, strict);
            finish(json_mode, View::Trace, outcome)
        }
        Command::Schema { action } => match action {
            SchemaAction::Template { name } => finish(json_mode, View::Schema, app::template(&source, name)),
            SchemaAction::List => finish(json_mode, View::Types, app::schema(&source, &[], true)),
            SchemaAction::Apply(args) => apply(&base_root, json_mode, strict, EditScope::Types, &args),
            SchemaAction::Get { types } => finish(json_mode, View::Schema, app::schema(&source, &types, false)),
        },
        Command::Fmt { write, rehash, paths } => {
            let outcome = app::fmt(&base_root, write, rehash, &paths, strict);
            finish(json_mode, View::Fmt, outcome)
        }
        Command::Resolve { write, paths } => finish(json_mode, View::Resolve, app::resolve(&base_root, write, &paths)),
        Command::Apply(args) => apply(&base_root, json_mode, strict, EditScope::Documents, &args),
        Command::Review { action } => match action {
            ReviewAction::List { stale, missing, suspicious, filter } => {
                finish(json_mode, View::Reviews, app::reviews(&source, &filter.into(), stale, missing, suspicious))
            }
            ReviewAction::Explain { id } => finish(json_mode, View::Explain, app::explain(&source, &id)),
            ReviewAction::Ack { targets, at, as_text, limit, migrate, write } => {
                let request = app::AckRequest { targets, at, as_text, limit, migrate, dry_run: !write };
                finish(json_mode, View::Ack, app::ack(&base_root, &request))
            }
        },
        Command::Export { html, out, filter, select } => {
            let format = match (html, out) {
                (Some(out), _) => app::ExportFormat::Html { out },
                (None, None) if json_mode => app::ExportFormat::Records,
                (None, out) => app::ExportFormat::Jsonl { out },
            };
            let outcome = app::export_selected(&base_root, &format, &filter.into(), &select);
            finish(json_mode, View::Export, outcome)
        }
        Command::View {
            edit,
            port,
            no_open,
        } => {
            let request = app::ViewRequest { port, edit };
            let outcome = app::view(&base_root, &request, |started| {
                announce_view(json_mode, started);
                if !no_open {
                    if let Err(err) = open_browser(&started.url) {
                        eprintln!("could not open a browser ({err}); open the URL manually");
                    }
                }
            });
            finish(json_mode, View::View, outcome)
        }
    }
}

/// Report the viewer address before serving, so callers can read it from a pipe.
fn apply(base_root: &Path, json_mode: bool, strict: bool, scope: EditScope, args: &ApplyArgs) -> i32 {
    if args.ops.is_none() && std::io::stdin().is_terminal() {
        return usage_error(json_mode, "the operations go in --ops FILE or in the standard input");
    }
    let outcome =
        app::apply_with_summary(base_root, scope, args.write, args.ops.as_deref(), args.expect_revision.as_deref(), strict, args.summary);
    finish(json_mode, if args.summary { View::ApplySummary } else { View::Apply }, outcome)
}

fn announce_view(json: bool, started: &app::ViewStarted) {
    use std::io::Write;
    if json {
        let data = serde_json::json!({
            "url": started.url,
            "port": started.port,
            "edit": started.edit,
            "token": started.token,
        });
        contract::output_json(true, data, &[], None);
    } else {
        let mode = if started.edit { "edit" } else { "read-only" };
        outln!("viewer ({mode}): {}", started.url);
        outln!("press Ctrl+C to stop");
    }
    let _ = std::io::stdout().flush();
}
