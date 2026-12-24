//! Validation and coverage scope: `check` and `trace --gaps`.

use std::path::{Path, PathBuf};

use crate::adapters::runner;
use crate::adapters::workspace::{self, load_project};
use crate::domain::model::{Diagnostic, Severity};
use crate::operations::{query, validate};

use super::{prepare_as_of, prepare_root, ExitPolicy, Outcome};

fn path_in_scopes(path: &str, scopes: &[String]) -> bool {
    scopes
        .iter()
        .any(|scope| scope.is_empty() || path == scope || path.starts_with(&format!("{scope}/")))
}

pub fn check(
    base_root: &Path,
    root_explicit: bool,
    paths: &[String],
    raw_as_of: Option<&str>,
    strict: bool,
    run: bool,
) -> Outcome {
    let mut root = base_root.to_path_buf();
    let mut paths: Vec<String> = paths.to_vec();

    // Convenience: `documentall check tests/fixtures/projects/demo` from a parent directory
    // treats a single directory containing documentall.toml as the root when
    // --root was not given explicitly.
    let profile_marker = crate::domain::profile::CONFIG_FILE;
    if !root_explicit && paths.len() == 1 && !root.join(profile_marker).is_file() {
        let candidate = PathBuf::from(&paths[0]);
        if candidate.is_dir() && candidate.join(profile_marker).is_file() {
            root = candidate;
            paths.clear();
        }
    }

    let root = match prepare_root(&root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let scopes = if paths.is_empty() {
        None
    } else {
        match workspace::resolve_check_scopes(&root, &paths) {
            Ok(scopes) => Some(scopes),
            Err(message) => return Outcome::usage(message),
        }
    };

    let mut project = match load_project(&root, Some(&as_of)) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    if run {
        runner::run_commands(&mut project);
    }
    let revision = query::project_revision(&project);
    let all_diagnostics = validate::validate_project(&project, Some(&as_of));
    let diagnostics: Vec<Diagnostic> = match scopes.as_deref() {
        None => all_diagnostics,
        Some(scopes) => all_diagnostics
            .into_iter()
            .filter(|diagnostic| path_in_scopes(&diagnostic.file, scopes))
            .collect(),
    };
    // `--strict` turns warnings (including pending `_ack` diagnostics) into
    // errors: the codes stay stable, only the severity is promoted.
    let diagnostics = ExitPolicy::apply_strict(diagnostics, strict);

    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let ok = errors == 0;
    let data = query::check_summary_scoped(&project, &diagnostics, scopes.as_deref());
    Outcome::completed(ok, data, diagnostics, Some(revision))
}

pub fn trace(base_root: &Path, raw_as_of: Option<&str>, strict: bool) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root, Some(&as_of)) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let all_diagnostics = validate::validate_project(&project, Some(&as_of));
    let data = query::gaps_from_diagnostics(&all_diagnostics);
    let all_diagnostics = ExitPolicy::apply_strict(all_diagnostics, strict);
    let blocking = ExitPolicy::has_errors(&all_diagnostics);
    Outcome::completed(!blocking, data, all_diagnostics, Some(revision))
}
