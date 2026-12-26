//! Clap argument definitions for the command-line adapter.

use std::path::PathBuf;

use clap::{Args, ColorChoice, Parser, Subcommand, ValueEnum};

use crate::operations::search::Match;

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
--ops takes a path relative to the root, or any absolute one.\n\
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

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(super) enum MatchLevel {
    /// Every word, also its start or with typos
    Fuzzy,
    /// Also only some of the words
    Related,
}

impl From<MatchLevel> for Match {
    fn from(level: MatchLevel) -> Self {
        match level {
            MatchLevel::Fuzzy => Match::Fuzzy,
            MatchLevel::Related => Match::Related,
        }
    }
}

const APPLY_HELP: &str = r#"Operations, in {"ops":[...]}:
  set, add, remove   id, field, value
  create             type, id, fields; parent or file; after
  move               id; parent or file; after or position
  rename             id, new_id
  retype             id, type
  flag               id, flag
  delete             id
All but create take expect_hash. A value is {"kind":"string"|"prose","text":...},
{"kind":"bare","value":...} or {"kind":"ref","id":...,"role":...}.
To change types: dall schema apply."#;

const SCHEMA_APPLY_HELP: &str = r#"Operations, in {"ops":[...]}, as in `dall apply`:
  rename             id, new_id
  move               id; parent (inside that type) or file (out of it); after or position
  delete             id
  create             type (_type, _field or _check), id, fields; parent or file; after
  set, add, remove   id, field, value
An id is a type, app::req; its field, app::req.owner; or its check, app::req._check.name.
The documents follow the new names and lose the deleted fields. Any other thing
that they have to change is left as W-TYPE-STALE, for `dall apply`."#;

#[derive(Debug, Args)]
pub(super) struct ApplyArgs {
    /// Preview changes without writing
    #[arg(long)]
    pub(super) dry_run: bool,
    /// Write changes atomically
    #[arg(long)]
    pub(super) write: bool,
    /// Operations JSON file (or - for stdin)
    #[arg(long, value_name = "FILE|-")]
    pub(super) ops: Option<String>,
    /// Require the current project revision to match HASH
    #[arg(long, value_name = "HASH")]
    pub(super) expect_revision: Option<String>,
}

#[derive(Debug, Subcommand)]
pub(super) enum SchemaAction {
    /// Names and labels of the types
    List,
    /// Show the types in full: all that the project uses, or only some
    Get {
        /// Whole name of a type, or its last segment if only one has it
        #[arg(value_name = "TYPE")]
        types: Vec<String>,
    },
    /// Change types, and with them their documents, with JSON operations
    #[command(after_help = SCHEMA_APPLY_HELP)]
    Apply(ApplyArgs),
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Validate profile, syntax, links, `_test` and the checks of each type
    Check {
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
        /// Run the programs that the project declares to check its `_test`
        #[arg(long)]
        run: bool,
        /// List only the errors, and say how many warnings there are of each code
        #[arg(long)]
        summary: bool,
    },
    /// Show a node (fields, children, nid, hash, span)
    Get {
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Find nodes by ID or text, the best matches first
    Search {
        /// Words to look for, in any order; an ID or a part of it also works
        #[arg(value_name = "QUERY")]
        query: Vec<String>,
        /// How much of the query a node needs; those without typos come first
        #[arg(long = "match", value_name = "LEVEL", value_enum, default_value_t = MatchLevel::Fuzzy)]
        level: MatchLevel,
        /// Only the nodes with this ID, where `*` is any text, as in 'FR-*'; repeatable
        #[arg(long, value_name = "PATTERN")]
        id: Vec<String>,
        /// Look for the words only in this field, or in `id`; repeatable
        #[arg(long, value_name = "FIELD")]
        field: Vec<String>,
        /// Only this type and those composed from it, by its whole name; repeatable
        #[arg(long, value_name = "TYPE")]
        kind: Vec<String>,
        /// Only files under this first-level folder; repeatable
        #[arg(long, value_name = "FOLDER")]
        folder: Vec<String>,
        /// Maximum number of results
        #[arg(long, value_name = "N", default_value_t = 20)]
        limit: usize,
    },
    /// Outgoing, incoming/inverse references and mentions
    Refs {
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Nodes dependent via references and mentions
    Impact {
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Minimal deterministic node context
    Context {
        #[arg(value_name = "ID")]
        id: String,
        /// Maximum output size in bytes
        #[arg(long, value_name = "N")]
        max_bytes: Option<usize>,
    },
    /// Checks that documents do not meet
    Trace {
        /// List the unmet checks (required)
        #[arg(long)]
        gaps: bool,
    },
    /// Types of the project: their fields, roles, children and checks
    Schema {
        #[command(subcommand)]
        action: SchemaAction,
    },
    /// Check or rewrite Documentall source files in canonical format
    Fmt {
        /// Report non-canonical files without writing (exit 1)
        #[arg(long)]
        check: bool,
        /// Rewrite non-canonical files atomically
        #[arg(long)]
        write: bool,
        /// Accept documents edited by hand: compute their `_hash` again
        #[arg(long)]
        rehash: bool,
        /// Optional project-relative paths limiting the scope
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
    },
    /// Change documents by ID, with JSON operations
    #[command(after_help = APPLY_HELP)]
    Apply(ApplyArgs),
    /// Record that a node was read at its current subtree hash (writes `_ack`)
    Ack {
        /// `<ID>` (with --at) or `<ID>=<h2_...>` pairs
        #[arg(value_name = "TARGETS")]
        targets: Vec<String>,
        /// Subtree hash read from `get`/`context`; required for the single-ID form
        #[arg(long, value_name = "H2")]
        at: Option<String>,
        /// Accept a mention without a node as text, such as a user name; repeatable
        #[arg(long, value_name = "NAME")]
        as_text: Vec<String>,
        /// Override the project `ack_limit` for this invocation
        #[arg(long, value_name = "N")]
        limit: Option<u64>,
        /// Renew the acknowledgements whose hash is of an earlier version of dall
        #[arg(long)]
        migrate: bool,
        /// Preview the canonical rewrite without writing
        #[arg(long)]
        dry_run: bool,
    },
    /// Export the read model (documentall.export)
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
    },
}
