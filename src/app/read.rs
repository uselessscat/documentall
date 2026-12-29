//! Read scope: node inspection commands (`get`, `search`, `refs`, `impact`, `context`).

use std::path::Path;

use serde_json::{json, Value};

use crate::adapters::fs_store;
use crate::adapters::workspace::{load_project, LoadedProject};
use crate::domain::model::Diagnostic;
use crate::domain::identity::explicit_flag;
use crate::operations::ack_index::{AckIndex, AckStatus};
use crate::operations::filter::Filter;
use crate::operations::read_export::read_export;
use crate::operations::{query, search as finder, validate};

use super::{not_found_diagnostic, prepare_root, ExitPolicy, Outcome, Source};

pub(super) struct ReadContext {
    pub project: LoadedProject,
    pub revision: String,
    pub diagnostics: Vec<Diagnostic>,
}

/// The project of a source and its revision, whatever is wrong in it.
pub(super) fn open(source: &Source) -> Result<(LoadedProject, String), Outcome> {
    match source {
        Source::Folder(root) => {
            let project = load_project(&prepare_root(root)?)
                .map_err(|diagnostics| Outcome::load_failure(diagnostics, None))?;
            let revision = query::project_revision(&project);
            Ok((project, revision))
        }
        Source::Export(file) => {
            let name = if file.as_os_str() == "-" { "standard input".into() } else { file.display().to_string() };
            let fail = |reason: String| Outcome::io(format!("Could not read the export '{name}': {reason}"));
            let text = fs_store::read_text(file).map_err(fail)?;
            read_export(&text).map_err(fail)
        }
    }
}

/// Every finding of a project, which an export already has.
pub(super) fn findings(project: &LoadedProject) -> Vec<Diagnostic> {
    match &project.exported {
        Some(exported) => exported.diagnostics.clone(),
        None => validate::validate_project(project),
    }
}

/// A project whose nodes can be read, even if some were edited by hand.
fn load_nodes(source: &Source) -> Result<ReadContext, Outcome> {
    load(source, |diagnostic| {
        ExitPolicy::is_blocking_read_error(diagnostic) && !ExitPolicy::is_edited_by_hand(diagnostic)
    })
}

pub(super) fn load_for_read(root: &Path) -> Result<ReadContext, Outcome> {
    load(&Source::Folder(root.to_path_buf()), ExitPolicy::is_blocking_read_error)
}

fn load(source: &Source, blocks: impl Fn(&Diagnostic) -> bool) -> Result<ReadContext, Outcome> {
    let (project, revision) = open(source)?;
    let diagnostics = findings(&project);
    if diagnostics.iter().any(blocks) {
        return Err(Outcome::domain_failure(diagnostics, Some(revision)));
    }
    Ok(ReadContext {
        project,
        revision,
        diagnostics,
    })
}

/// What was read, with the findings of those nodes; the others only count.
fn answer(data: Value, diagnostics: Vec<Diagnostic>, revision: String, ids: &[&str]) -> Outcome {
    Outcome::success(data, diagnostics, Some(revision))
        .showing(|diagnostic| diagnostic.node.as_deref().is_some_and(|node| ids.contains(&node)))
}

pub fn get(source: &Source, id: &str) -> Outcome {
    let context = match load_nodes(source) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::get_node(&context.project, id) {
        Ok(data) => answer(data, context.diagnostics, context.revision, &[id]),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn reviews(source: &Source, filter: &Filter, stale: bool, missing: bool, suspicious: bool) -> Outcome {
    let ctx = match load_nodes(source) {
        Ok(ctx) => ctx,
        Err(outcome) => return outcome,
    };
    let project = &ctx.project;
    let written: Vec<_> = project.all_nodes().into_iter().map(|node| node.kind.as_str()).collect();
    if let Err(errors) = filter.check(&project.profile, &written) {
        return Outcome::domain_failure(errors, Some(ctx.revision));
    }
    let index = AckIndex::build(project);
    let all = !(stale || missing || suspicious);
    let mut entries = Vec::new();
    let mut counts = [0usize; 3];
    for node in filter.select(&project.profile, project.roots()) {
        let entry = index.entry(&node.id).expect("indexed node");
        let flag = explicit_flag(node);
        let states = [entry.status == AckStatus::Stale, entry.status == AckStatus::Missing, flag.is_some()];
        if !states.iter().zip([stale, missing, suspicious]).any(|(&has, asked)| has && (all || asked)) {
            continue;
        }
        for (count, has) in counts.iter_mut().zip(states) {
            *count += usize::from(has);
        }
        entries.push(json!({
            "id":entry.id, "type":entry.kind, "file":entry.file, "nid":entry.nid, "flag":flag,
            "status":if entry.outdated { "outdated" } else { entry.status.label() },
            "subtree_hash":entry.subtree_hash, "ack":entry.ack, "needs_ack":entry.needs_ack,
        }));
    }
    let [stale, missing, suspicious] = counts;
    let unused = validate::unused_type_diagnostics(project);
    let unused_names: Vec<String> = unused.iter().filter_map(|diagnostic| diagnostic.node.clone()).collect();
    let mut diagnostics = ctx.diagnostics;
    diagnostics.extend(unused);
    Outcome::success(
        json!({
            "stale":stale,"missing":missing,"suspicious":suspicious,
            "unused":unused_names.len(),"unused_types":unused_names,"entries":entries
        }),
        diagnostics,
        Some(ctx.revision),
    )
    .showing(|diagnostic| {
        ExitPolicy::is_edited_by_hand(diagnostic) || diagnostic.code == validate::W_TYPE_UNUSED
    })
}

pub fn explain(source: &Source, id: &str) -> Outcome {
    let ctx = match load_nodes(source) {
        Ok(ctx) => ctx,
        Err(outcome) => return outcome,
    };
    let index = AckIndex::build(&ctx.project);
    let Some(entry) = index.entry(id) else {
        return Outcome::domain_failure(vec![not_found_diagnostic(id)], Some(ctx.revision));
    };
    let node = ctx.project.find_node(id).expect("indexed node");
    let flag = explicit_flag(node);
    let mut reasons = Vec::new();
    if entry.children > 0 {
        reasons.push("children");
    }
    if !entry.incoming.is_empty() {
        reasons.push("incoming_references");
    }
    if ctx.project.parent_of(id).is_none() && (!entry.points_to.is_empty() || !ctx.project.evidence(node).is_empty()) {
        reasons.push("root_dependencies");
    }
    if flag.is_some() {
        reasons.push("suspicious");
    }
    let dependencies: Vec<_> = entry.points_to.keys().filter_map(|target| index.entry(target)).collect();
    let pending: Vec<_> = dependencies
        .iter()
        .filter(|target| target.status != AckStatus::Ok)
        .map(|target| json!({"id":target.id,"status":if target.outdated { "outdated" } else { target.status.label() }}))
        .collect();
    let mut data = json!(entry);
    if entry.outdated {
        data["status"] = json!("outdated");
    }
    data["flag"] = json!(flag);
    data["reasons"] = json!(reasons);
    data["dependencies"] = json!(dependencies.iter().map(|target| &target.id).collect::<Vec<_>>());
    data["pending_dependencies"] = json!(pending);
    data["unresolved"] = json!(index.unresolved_under(id));
    answer(data, ctx.diagnostics, ctx.revision, &[id])
}

pub fn search(source: &Source, request: &finder::Request) -> Outcome {
    if request.query.trim().is_empty() && request.filter.is_empty() {
        return Outcome::usage("search requires a query or a filter: --id, --type, --folder, --parent or --without");
    }
    let context = match load_nodes(source) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match finder::search(&context.project, request) {
        Ok(found) => {
            let data = serde_json::to_value(&found).unwrap_or(Value::Null);
            let ids: Vec<&str> = found.results.iter().map(|hit| hit.id.as_str()).collect();
            answer(data, context.diagnostics, context.revision, &ids)
        }
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn refs(source: &Source, id: &str) -> Outcome {
    let context = match load_nodes(source) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::refs_for(&context.project, id) {
        Ok(data) => answer(data, context.diagnostics, context.revision, &[id]),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn impact(source: &Source, id: &str) -> Outcome {
    let context = match load_nodes(source) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::impact_of(&context.project, id) {
        Ok(dependents) => {
            answer(json!({ "dependents": dependents }), context.diagnostics, context.revision, &[id])
        },
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn context(
    source: &Source,
    id: &str,
    max_bytes: Option<usize>,
) -> Outcome {
    let context = match load_nodes(source) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    if context.project.find_node(id).is_none() {
        return Outcome::domain_failure(vec![not_found_diagnostic(id)], Some(context.revision));
    }
    let result = query::context_for(&context.project, &context.diagnostics, id, max_bytes);
    let data = serde_json::to_value(&result).unwrap_or(Value::Null);
    answer(data, context.diagnostics, context.revision, &[id])
}
