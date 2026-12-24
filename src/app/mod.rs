//! Application layer: orchestrates operations, adapters and business policy
//! for each CLI command, returning structured outcomes without printing or
//! parsing command-line arguments.
//!
//! The module is split by ámbito (scope of responsibility):
//! - `policy.rs`: shared outcome type, exit classes and diagnostic policy.
//! - `read.rs`: node inspection commands (`get`, `refs`, `impact`, `context`).
//! - `validation.rs`: verification and coverage commands (`check`, `trace --gaps`).
//! - `sources.rs`: external source status report.
//! - `profile.rs`: profile schema inspection (`schema`).
//! - `edit.rs`: semantic edit orchestration (`apply`).
//! - `ack.rs`: anti-rot acknowledgements (`ack`).
//! - `export.rs`: versioned export (`export --jsonl|--html`).
//! - `view.rs`: local viewer server (`view`, `view --edit`).
//! - `proposals.rs`: changes previewed in the viewer, waiting for confirmation.
//! - `fmt.rs`: canonical formatting (`fmt --check|--write`).
//!
//! The public API stays flat (`app::check`, `app::get`, ...), so callers do
//! not depend on the internal file layout.

mod ack;
mod edit;
mod export;
mod fmt;
mod policy;
mod profile;
mod proposals;
mod read;
mod sources;
mod validation;
mod view;

pub use ack::{ack, AckRequest};
pub use edit::apply;
pub use export::{export, ExportFormat};
pub use fmt::fmt;
pub use policy::{ExitClass, ExitPolicy, Outcome};
pub use profile::schema;
pub use read::{context, get, impact, refs};
pub use sources::sources;
pub use validation::{check, trace};
pub use view::{view, ViewRequest, ViewStarted};

use std::path::{Path, PathBuf};

use crate::adapters::{clock, workspace};
use crate::domain::model::Diagnostic;

/// Resolve and validate the project root or return a usage/IO outcome.
pub(crate) fn prepare_root(root: &Path) -> Result<PathBuf, Outcome> {
    workspace::resolve_root(root).map_err(Outcome::io)
}

/// Resolve the effective `--as-of` date or return a usage outcome.
pub(crate) fn prepare_as_of(raw: Option<&str>) -> Result<String, Outcome> {
    clock::effective_as_of(raw).map_err(Outcome::usage)
}

/// Not-found diagnostic shared by read use cases.
pub(crate) fn not_found_diagnostic(id: &str) -> Diagnostic {
    Diagnostic::error("E-NOT-FOUND", format!("Node '{id}' does not exist"), "")
        .on_node(id.to_string())
}
