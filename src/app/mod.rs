//! Application layer: orchestrates operations, adapters and business policy
//! for each CLI command, returning structured outcomes without printing or
//! parsing command-line arguments.
//!
//! The module is split by ámbito (scope of responsibility):
//! - `policy.rs`: shared outcome type, exit classes and diagnostic policy.
//! - `read.rs`: node inspection commands (`get`, `search`, `refs`, `impact`,
//!   `context`).
//! - `validation.rs`: verification commands (`check`, `trace`).
//! - `profile.rs`: profile schema inspection (`schema`).
//! - `edit.rs`: semantic edit orchestration (`apply`).
//! - `ack.rs`: anti-rot acknowledgements (`ack`).
//! - `export.rs`: export (records or a viewer folder).
//! - `view.rs`: local viewer server (`view`, `view --edit`).
//! - `proposals.rs`: changes previewed in the viewer, waiting for confirmation.
//! - `fmt.rs`: canonical formatting (`fmt`).
//! - `resolve.rs`: conflicts of a merge in computed lines (`resolve`).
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
mod resolve;
mod validation;
mod view;

pub use ack::{ack, AckRequest};
pub use crate::operations::edit::Scope as EditScope;
pub use edit::{apply, apply_with_summary};
pub use export::{export, export_selected, ExportFormat};
pub use fmt::fmt;
pub use policy::{ExitClass, ExitPolicy, Outcome};
pub use profile::{schema, template};
pub use read::{context, explain, get, impact, refs, reviews, search};
pub use resolve::resolve;
pub use validation::{check, trace};
pub use view::{view, ViewRequest, ViewStarted};

use std::path::{Path, PathBuf};

use crate::adapters::workspace;
use crate::domain::model::Diagnostic;

/// Where a read gets the project from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Its folder.
    Folder(PathBuf),
    /// A file with the output of `dall export`, or `-` for the standard input.
    Export(PathBuf),
}

/// Resolve and validate the project root or return a usage/IO outcome.
pub(crate) fn prepare_root(root: &Path) -> Result<PathBuf, Outcome> {
    workspace::resolve_root(root).map_err(Outcome::io)
}

/// Not-found diagnostic shared by read use cases.
pub(crate) fn not_found_diagnostic(id: &str) -> Diagnostic {
    Diagnostic::error("E-NOT-FOUND", format!("Node '{id}' does not exist"), "")
        .on_node(id.to_string())
}
