//! Acknowledgement scope: the `ack` command that writes `_ack`.
//!
//! Syntax accepted by the CLI:
//!
//! ```text
//! documentall ack <ID> --at <h2_...> [--limit N] [--dry-run]
//! documentall ack <ID1>=<h2_...> <ID2>=<h2_...> ... [--limit N] [--dry-run]
//! ```
//!
//! `--at` is mandatory for the single-ID form (it is the proof that the agent
//! read the node); the batch form carries the hash in every pair. Any mismatch
//! against the node's current derived subtree hash is `E-ACK-HASH-MISMATCH`
//! (exit 1) and nothing is written.
//!
//! `ack` validates structure and identity with `as_of = None`, so it is
//! deterministic and never blocked by date-dependent source expiry (`check`
//! still reports it). Exceeding the effective limit is `E-ACK-LIMIT` (exit 1,
//! nothing written) and a non-positive `--limit` is a usage error (exit 2).

use std::collections::BTreeSet;
use std::path::Path;

use crate::adapters::workspace::{load_profile, load_project};
use crate::domain::profile::DEFAULT_ACK_LIMIT;
use crate::operations::ack::prepare_ack;
use crate::operations::query::project_revision;

use super::proposals::Prepared;
use super::{prepare_root, Outcome};

/// Parsed `ack` invocation.
#[derive(Clone, Debug, Default)]
pub struct AckRequest {
    /// Raw positional targets: `ID` (single form) or `ID=h2_...` (batch form).
    pub targets: Vec<String>,
    /// Subtree hash the agent read; required by the single-ID form.
    pub at: Option<String>,
    /// Per-invocation override of `documentall.toml`'s `ack_limit`.
    pub limit: Option<u64>,
    /// Preview the canonical rewrite without writing.
    pub dry_run: bool,
}

fn parse_targets(request: &AckRequest) -> Result<Vec<(String, String)>, String> {
    if request.targets.is_empty() {
        return Err(
            "ack requires at least one target: `ack <ID> --at <h2_...>` or `ack <ID>=<h2_...> ...`"
                .to_string(),
        );
    }
    let mut pairs: Vec<(String, String)> = Vec::with_capacity(request.targets.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut saw_pair = false;
    let mut saw_plain = false;
    for raw in &request.targets {
        match raw.split_once('=') {
            Some((id, hash)) => {
                saw_pair = true;
                let id = id.trim();
                let hash = hash.trim();
                if id.is_empty() || hash.is_empty() {
                    return Err(format!(
                        "invalid target '{raw}': expected <ID>=<h2_...> with a non-empty ID and hash"
                    ));
                }
                if !seen.insert(id.to_string()) {
                    return Err(format!("duplicate acknowledgement target '{id}'"));
                }
                pairs.push((id.to_string(), hash.to_string()));
            }
            None => {
                saw_plain = true;
                let id = raw.trim();
                if id.is_empty() {
                    return Err("empty acknowledgement target".to_string());
                }
                if !seen.insert(id.to_string()) {
                    return Err(format!("duplicate acknowledgement target '{id}'"));
                }
                pairs.push((id.to_string(), String::new()));
            }
        }
    }
    if saw_pair && saw_plain {
        return Err(
            "ack targets must all use the <ID>=<h2_...> form or a single <ID> with --at"
                .to_string(),
        );
    }
    match (&request.at, saw_pair) {
        (Some(_), true) => Err("--at cannot be combined with <ID>=<h2_...> targets".to_string()),
        (Some(at), false) => {
            if pairs.len() != 1 {
                return Err(
                    "--at acknowledges exactly one node; use <ID>=<h2_...> pairs for a batch"
                        .to_string(),
                );
            }
            if at.trim().is_empty() {
                return Err("--at requires a subtree hash".to_string());
            }
            pairs[0].1 = at.trim().to_string();
            Ok(pairs)
        }
        (None, true) => Ok(pairs),
        (None, false) => {
            Err("ack requires --at <h2_...> (proof of reading) or <ID>=<h2_...> pairs".to_string())
        }
    }
}

pub fn ack(base_root: &Path, request: &AckRequest) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let prepared = match prepare(&root, request, None) {
        Ok(prepared) => prepared,
        Err(outcome) => return outcome,
    };
    if request.dry_run {
        return prepared.outcome;
    }
    let mut outcome = prepared.write(&root);
    if outcome.ok {
        outcome.revision = load_project(&root, None)
            .ok()
            .map(|project| project_revision(&project));
    }
    outcome
}

/// Verify the acknowledgements over a resolved root and compute what they
/// would write, without writing.
pub(super) fn prepare(
    root: &Path,
    request: &AckRequest,
    expect_revision: Option<&str>,
) -> Result<Prepared, Outcome> {
    if request.limit == Some(0) {
        return Err(Outcome::usage("--limit must be a positive integer"));
    }
    let pairs = parse_targets(request).map_err(Outcome::usage)?;

    // Effective limit: `--limit` overrides `documentall.toml`'s `ack_limit`,
    // which itself falls back to the documented default.
    let config_limit = load_profile(root)
        .ok()
        .and_then(|profile| profile.ack_limit);
    let limit = request.limit.or(config_limit).unwrap_or(DEFAULT_ACK_LIMIT);

    let (change, result) = prepare_ack(root, &pairs, limit, expect_revision)
        .map_err(|diagnostics| Outcome::load_failure(diagnostics, None))?;
    let data = serde_json::json!({
        "acked": result.acked,
        "changed_files": result.changed_files,
        "diff": result.diff,
        "dry_run": result.dry_run,
        "limit": result.limit,
    });
    let revision = Some(change.base_revision.clone());
    Ok(Prepared {
        change,
        outcome: Outcome::success(data, Vec::new(), revision),
    })
}
