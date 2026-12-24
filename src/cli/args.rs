//! Clap argument definitions for the command-line adapter.

use std::path::PathBuf;

use clap::{ColorChoice, Parser, Subcommand};

pub(super) const HELP_TEMPLATE: &str = "{name} {version} — structured, verifiable documentation\n\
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
`ack <ID> --at <h2_...>` records that the node was read at that subtree hash;\n\
`ack <ID>=<h2_...> ...` acknowledges a batch (at most ack_limit nodes).\n\
`export` needs --jsonl, --html [DIR] or the global --json (records in the envelope).\n\
`view` is read-only unless --edit is given and never listens outside 127.0.0.1.\n\
--strict promotes validation warnings (including pending _ack) to errors.\n\
Exit codes: 0 success, 1 domain rejection, 2 usage/IO error.";

#[derive(Debug, Parser)]
#[command(
    name = "dall",
    version = env!("CARGO_PKG_VERSION"),
    about = "structured, verifiable documentation",
    disable_help_subcommand = true,
    propagate_version = true,
    color = ColorChoice::Never,
    help_template = HELP_TEMPLATE
)]
pub(super) struct Cli {
    /// Uniform JSON envelope on stdout (includes project revision)
    #[arg(long, global = true)]
    pub(super) json: bool,

    /// Project root (defaults to current directory)
    #[arg(long, value_name = "DIR", global = true)]
    pub(super) root: Option<PathBuf>,

    /// Promote validation warnings (including pending acknowledgements) to errors
    #[arg(long, global = true)]
    pub(super) strict: bool,

    #[command(subcommand)]
    pub(super) command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Validate profile, syntax, links, sources and coverage
    Check {
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
        /// Run the programs that the project declares to check its `_test`
        #[arg(long)]
        run: bool,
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
    /// Check or rewrite .dall files in canonical format
    Fmt {
        /// Report non-canonical files without writing (exit 1)
        #[arg(long)]
        check: bool,
        /// Rewrite non-canonical files atomically
        #[arg(long)]
        write: bool,
        /// Optional project-relative paths limiting the scope
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
    },
    /// Apply semantic JSON operations by ID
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
    /// Record that a node was read at its current subtree hash (writes `_ack`)
    Ack {
        /// `<ID>` (with --at) or `<ID>=<h2_...>` pairs
        #[arg(value_name = "TARGETS")]
        targets: Vec<String>,
        /// Subtree hash read from `get`/`context`; required for the single-ID form
        #[arg(long, value_name = "H2")]
        at: Option<String>,
        /// Override the project `ack_limit` for this invocation
        #[arg(long, value_name = "N")]
        limit: Option<u64>,
        /// Preview the canonical rewrite without writing
        #[arg(long)]
        dry_run: bool,
    },
    /// Export the versioned read model (documentall.export/v1)
    Export {
        /// Write JSON Lines, one record per line
        #[arg(long, conflicts_with = "html")]
        jsonl: bool,
        /// Write a read-only viewer folder (defaults to the project name)
        #[arg(long, value_name = "DIR", num_args = 0..=1)]
        html: Option<Option<PathBuf>>,
        /// Destination of --jsonl (defaults to stdout)
        #[arg(long, value_name = "FILE", requires = "jsonl")]
        out: Option<PathBuf>,
        /// Evaluation date (defaults to today UTC)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
    /// Browse the model in a local viewer on 127.0.0.1
    View {
        /// Allow edits through semantic operations and ack
        #[arg(long)]
        edit: bool,
        /// Local port (defaults to an ephemeral one)
        #[arg(long, value_name = "N", default_value_t = 0)]
        port: u16,
        /// Print the URL without opening a browser
        #[arg(long)]
        no_open: bool,
        /// Evaluation date (defaults to today UTC on every load)
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<String>,
    },
}
