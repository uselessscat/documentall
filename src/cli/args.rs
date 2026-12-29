//! Clap argument definitions for the command-line adapter.

use std::path::PathBuf;

use clap::{Args, ColorChoice, Parser, Subcommand, ValueEnum};

use crate::operations::filter::Filter;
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
apply, schema apply, fmt, resolve and review ack only show what they would write: --write writes it.\n\
--ops takes a path relative to the root, or any absolute one.\n\
--from answers get, search, refs, impact, context, trace, schema list/get and review list/explain.\n\
`review list` finds pending reviews. Read the content before using `review ack`.\n\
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

    /// Read from the output of `dall export` instead of a project; `-` is the standard input
    #[arg(long, value_name = "FILE", global = true, conflicts_with = "root")]
    pub(super) from: Option<PathBuf>,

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
  replace            id, field, old, new; all, if a text has it several times
  create             type, id, fields (a list for several values), children (root IDs); parent or file; after or position
  move               id; parent or file; after or position; external
  rename             id, new_id
  retype             id, type; fields: {"old_name":"new_name","unwanted":null}
  flag               id, flag
  delete             id
Only with parent: after a sibling ID or position "start"/"end".
With external:true, move to a parent keeps the file, move to a file keeps
the parent and order. In .dall the external child slot is `_child: @ID`.
File paths are relative to the project, without extension. Existing document
files accept additional roots. Delete cascades across files.
Except for create, rename and move to a file, use "where":{...} in place of id
to match documents by id ('FR-*'), type, folder, parent or without (a field).
Only structural changes (move, retype, delete) can leave new type migrations
on existing documents. Check to_migrate before writing.
With id, all but create take expect_hash. A value is
{"kind":"string"|"prose"|"bare","value":...} or {"kind":"ref","id":...,"role":...},
as `dall get` and `dall export` give it. To change types: dall schema apply."#;

const SCHEMA_APPLY_HELP: &str = r#"Operations, in {"ops":[...]}, as in `dall apply`:
  rename             id, new_id
  move               id; parent (inside that type) or file (out of it); after or position
  delete             id
  create             type (_type, _field or _check), id, fields; parent (with after or position) or file
  set, add, remove   id, field, value
  replace            id, field, old, new: another name for a value of an enum or a role
An id is a type, app::req; its field, app::req.owner; or its check, app::req._check.name.
The documents follow the new names and lose the deleted fields. Any other thing
that they have to change is left as W-TYPE-STALE, with its operation for `dall apply`;
{"ops":[]} only lists what is left."#;

/// The same names as in the `where` of `dall apply`.
#[derive(Debug, Args)]
#[command(next_help_heading = "Only the documents")]
pub(super) struct FilterArgs {
    /// With this ID, where `*` is any text, as in 'FR-*'; repeatable
    #[arg(long, value_name = "PATTERN")]
    id: Vec<String>,
    /// Of this type or composed from it, by its whole name; repeatable
    #[arg(long = "type", value_name = "TYPE")]
    types: Vec<String>,
    /// Inside this folder, at any depth; repeatable
    #[arg(long, value_name = "FOLDER")]
    folder: Vec<String>,
    /// Directly inside the document with this ID, which can have `*`; repeatable
    #[arg(long, value_name = "PATTERN")]
    parent: Vec<String>,
    /// That do not have this field; repeatable
    #[arg(long, value_name = "FIELD")]
    without: Vec<String>,
}

impl From<FilterArgs> for Filter {
    fn from(args: FilterArgs) -> Self {
        Filter { ids: args.id, types: args.types, folders: args.folder, parents: args.parent, without: args.without }
    }
}

#[derive(Debug, Args)]
pub(super) struct ApplyArgs {
    /// Counts of changes and pending reviews, without diff or lists of nodes
    #[arg(long)]
    pub(super) summary: bool,
    /// Write the changes; without it, they are only shown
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
    /// A create operation with all effective fields. Fill in nulls or omit optional fields
    Template {
        #[arg(value_name = "TYPE")]
        name: String,
    },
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
        /// With --strict, pending reviews are still warnings: only the rest has to be right
        #[arg(long)]
        allow_pending: bool,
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
        /// Look for the words only in this field, or in `id`; repeatable
        #[arg(long, value_name = "FIELD")]
        field: Vec<String>,
        /// Maximum number of results
        #[arg(long, value_name = "N", default_value_t = 20)]
        limit: usize,
        #[command(flatten)]
        filter: FilterArgs,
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
    Trace,
    /// Types of the project: their fields, roles, children and checks
    Schema {
        #[command(subcommand)]
        action: SchemaAction,
    },
    /// Canonical format of the files; exit 1 if some does not have it
    Fmt {
        /// Rewrite those files; without it, the changes are only shown
        #[arg(long)]
        write: bool,
        /// Accept documents edited by hand: compute their `_hash` again
        #[arg(long)]
        rehash: bool,
        /// Optional project-relative paths limiting the scope
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
    },
    /// After a Git merge, settle the conflicts that are only of `_hash` and `_ack`
    Resolve {
        /// Rewrite those files; without it, the changes are only shown
        #[arg(long)]
        write: bool,
        /// Optional project-relative paths limiting the scope
        #[arg(value_name = "PATHS")]
        paths: Vec<String>,
    },
    /// Change documents by ID, with JSON operations
    #[command(after_help = APPLY_HELP)]
    Apply(ApplyArgs),
    /// Inspect pending reviews and record explicit acknowledgements
    Review {
        #[command(subcommand)]
        action: ReviewAction,
    },
    /// Write the documents and all that is known of them as JSON Lines
    Export {
        /// Write a read-only viewer folder instead (defaults to the project name)
        #[arg(long, value_name = "DIR", num_args = 0..=1)]
        html: Option<Option<PathBuf>>,
        /// File for the records (defaults to stdout)
        #[arg(long, value_name = "FILE", conflicts_with = "html")]
        out: Option<PathBuf>,
        /// Only the named node properties or fields, e.g. id,hash,title,file
        #[arg(long, value_delimiter = ',', value_name = "COLUMNS", conflicts_with = "html")]
        select: Vec<String>,
        #[command(flatten)]
        filter: FilterArgs,
    },
    /// Browse the model in a local viewer on 127.0.0.1
    View {
        /// Allow edits through semantic operations and explicit reviews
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

impl Command {
    /// Whether it answers from an export (`--from`), which cannot be changed and
    /// has neither the files of the project nor its tests.
    pub(super) fn reads_exports(&self) -> bool {
        match self {
            Self::Get { .. } | Self::Search { .. } | Self::Refs { .. } | Self::Impact { .. } | Self::Context { .. } | Self::Trace => true,
            Self::Schema { action } => matches!(action, SchemaAction::List | SchemaAction::Get { .. }),
            Self::Review { action } => matches!(action, ReviewAction::List { .. } | ReviewAction::Explain { .. }),
            _ => false,
        }
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum ReviewAction {
    /// Pending or flagged documents, with counts and current hashes
    List {
        /// Include stale acknowledgements, including those from an older hash version
        #[arg(long)]
        stale: bool,
        /// Include documents that require an acknowledgement but lack one
        #[arg(long)]
        missing: bool,
        /// Include documents flagged as suspicious
        #[arg(long)]
        suspicious: bool,
        #[command(flatten)]
        filter: FilterArgs,
    },
    /// Current review obligations, dependencies and saved hash
    Explain {
        /// ID of the document to explain
        id: String,
    },
    /// Record a completed review at the exact subtree hash read (writes `_ack`)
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
        /// Write the acknowledgements; without it, they are only shown
        #[arg(long)]
        write: bool,
    },
}
