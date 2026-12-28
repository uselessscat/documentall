//! Validation scope: `check` and `trace`.

use std::path::{Path, PathBuf};

use crate::adapters::runner;
use crate::adapters::workspace::{self, load_project};
use crate::domain::model::{Diagnostic, Severity};
use crate::operations::findings::count;
use crate::operations::{query, validate};

use super::{prepare_root, ExitPolicy, Outcome};

fn path_in_scopes(path: &str, scopes: &[String]) -> bool {
    scopes
        .iter()
        .any(|scope| scope.is_empty() || path == scope || path.starts_with(&format!("{scope}/")))
}

pub fn check(
    base_root: &Path,
    root_explicit: bool,
    paths: &[String],
    strict: bool,
    run: bool,
    summary: bool,
    allow_pending: bool,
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
    let scopes = if paths.is_empty() {
        None
    } else {
        match workspace::resolve_check_scopes(&root, &paths) {
            Ok(scopes) => Some(scopes),
            Err(message) => return Outcome::usage(message),
        }
    };

    let mut project = match load_project(&root) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    if run {
        runner::run_commands(&mut project, |file| {
            scopes.as_deref().is_none_or(|scopes| path_in_scopes(file, scopes))
        });
    }
    let revision = query::project_revision(&project);
    let mut all_diagnostics = validate::validate_project(&project);
    validate::enforce_linked_tests(&project, &mut all_diagnostics);
    let diagnostics: Vec<Diagnostic> = match scopes.as_deref() {
        None => all_diagnostics,
        Some(scopes) => all_diagnostics
            .into_iter()
            // The configuration is of the whole project, whatever is asked for.
            .filter(|diagnostic| {
                diagnostic.file == project.config_path || path_in_scopes(&diagnostic.file, scopes)
            })
            .collect(),
    };
    // `--strict` turns warnings (including pending `_ack` diagnostics) into
    // errors: the codes stay stable, only the severity is promoted.
    let by_code = count(&diagnostics);
    // A summary names what is wrong and only counts what is pending, also when
    // `--strict` makes both fail.
    let warnings = if summary {
        let (warnings, errors): (Vec<_>, Vec<_>) =
            diagnostics.iter().cloned().partition(|diagnostic| diagnostic.severity == Severity::Warning);
        Some((count(&warnings), errors))
    } else {
        None
    };
    let diagnostics = if strict && allow_pending {
        ExitPolicy::apply_strict_but_reviews(diagnostics)
    } else {
        ExitPolicy::apply_strict(diagnostics, strict)
    };

    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let ok = errors == 0;
    let mut data = query::check_summary_scoped(&project, &diagnostics, scopes.as_deref());
    data["by_code"] = serde_json::json!(by_code);
    match warnings {
        Some((omitted, errors)) => Outcome::completed(ok, data, errors, Some(revision)).omitted(omitted),
        None => Outcome::completed(ok, data, diagnostics, Some(revision)),
    }
}

pub fn trace(base_root: &Path, strict: bool) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let all_diagnostics = validate::validate_project(&project);
    let gaps = ExitPolicy::apply_strict(query::trace_gap_diagnostics(&project), strict);
    let data = query::gaps_json(&gaps);
    let all_diagnostics = ExitPolicy::apply_strict(all_diagnostics, strict);
    let blocking = ExitPolicy::has_errors(&all_diagnostics);
    // Other pending warnings are not gaps.
    Outcome::completed(!blocking, data, all_diagnostics, Some(revision))
        .showing(|diagnostic| diagnostic.severity == Severity::Error || gaps.contains(diagnostic))
}
