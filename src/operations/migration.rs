//! What the documents do not say as their types ask, and what to do about it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{json, Value as Json};

use crate::adapters::workspace::LoadedProject;
use crate::domain::model::{Diagnostic, Node, Value};
use crate::domain::profile::{FieldDef, FieldType};
use crate::operations::filter::Filter;

/// The same problem in documents of the same type.
#[derive(Clone, Debug, Serialize)]
pub struct ToMigrate {
    #[serde(rename = "type")]
    pub kind: String,
    pub field: Option<String>,
    pub code: String,
    /// What is wrong in the first one.
    pub example: String,
    pub nodes: Vec<String>,
    /// Operations of `dall apply` that put it right. A `null` is what somebody
    /// has to decide.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Json>,
}

pub(super) fn to_migrate<'a>(
    project: &LoadedProject,
    problems: impl IntoIterator<Item = &'a Diagnostic>,
) -> Vec<ToMigrate> {
    let nodes: BTreeMap<&str, &Node> = project.all_nodes().into_iter().map(|node| (node.id.as_str(), node)).collect();
    let mut groups: BTreeMap<(&str, Option<&str>, &str), ToMigrate> = BTreeMap::new();
    for problem in problems {
        let id = problem.node.as_deref().unwrap_or_default();
        let kind = nodes.get(id).map(|node| node.kind.as_str()).unwrap_or_default();
        let group = groups.entry((kind, problem.field.as_deref(), &problem.code)).or_insert_with(|| ToMigrate {
            kind: kind.to_string(),
            field: problem.field.clone(),
            code: problem.code.clone(),
            example: problem.message.clone(),
            nodes: Vec::new(),
            ops: Vec::new(),
        });
        if group.nodes.last().is_none_or(|last| last != id) {
            group.nodes.push(id.to_string());
        }
    }
    let mut groups: Vec<ToMigrate> = groups.into_values().collect();
    for group in &mut groups {
        let nodes: Vec<&Node> = group.nodes.iter().filter_map(|id| nodes.get(id.as_str()).copied()).collect();
        group.ops = operations(project, group, &nodes);
    }
    groups
}

fn operations(project: &LoadedProject, group: &ToMigrate, nodes: &[&Node]) -> Vec<Json> {
    let kind = group.kind.as_str();
    let of_type = Filter { types: vec![kind.to_string()], ..Filter::default() };
    let field = group.field.as_deref().unwrap_or_default();
    let def = project.profile.types.get(kind).and_then(|def| def.fields.get(field));
    let has = |node: &Node, value: Option<&str>| {
        node.fields.iter().any(|found| found.key == field && value.is_none_or(|value| bare(&found.value) == Some(value)))
    };
    match (group.code.as_str(), def) {
        ("E-FIELD-MISSING", Some(def)) => {
            let filter = Filter { without: vec![field.to_string()], ..of_type };
            let op = if def.many { "add" } else { "set" };
            let filter = only(project, filter, nodes, &|_| true);
            vec![json!({"op": op, "where": filter, "field": field, "value": to_fill(def)})]
        }
        ("E-FIELD-UNKNOWN", _) => {
            let filter = only(project, of_type, nodes, &|node| has(node, None));
            vec![json!({"op": "remove", "where": filter, "field": field})]
        }
        ("E-ENUM", Some(def)) => {
            let values = nodes.iter().flat_map(|node| &node.fields).filter(|found| found.key == field);
            let wrong: BTreeSet<&str> = values
                .filter_map(|found| bare(&found.value))
                .filter(|value| !def.values.iter().any(|allowed| allowed == value))
                .collect();
            wrong
                .into_iter()
                .map(|value| {
                    let having: Vec<&Node> = nodes.iter().filter(|node| has(node, Some(value))).copied().collect();
                    let filter = only(project, of_type.clone(), &having, &|node| has(node, Some(value)));
                    json!({"op": "replace", "where": filter, "field": field, "old": value, "new": null})
                })
                .collect()
        }
        ("E-TYPE-UNKNOWN", _) => {
            vec![json!({"op": "retype", "where": only(project, of_type, nodes, &|_| true), "type": null})]
        }
        _ => Vec::new(),
    }
}

fn bare(value: &Value) -> Option<&str> {
    match value {
        Value::Bare { value } => Some(value),
        _ => None,
    }
}

/// `filter`, if what it asks for and `changes` is only `nodes`; if not, their IDs.
fn only(project: &LoadedProject, filter: Filter, nodes: &[&Node], changes: &dyn Fn(&Node) -> bool) -> Filter {
    let roots = project.files.iter().flat_map(|file| file.roots());
    let mut found: Vec<&str> = Vec::new();
    for node in filter.select(&project.profile, roots) {
        if changes(node) {
            found.push(&node.id);
        }
    }
    let mut asked: Vec<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
    found.sort_unstable();
    asked.sort_unstable();
    if found == asked {
        return filter;
    }
    Filter { ids: nodes.iter().map(|node| node.id.clone()).collect(), ..Filter::default() }
}

/// A value of the class of the field, without what somebody has to write.
fn to_fill(def: &FieldDef) -> Json {
    match def.field_type {
        FieldType::Ref if def.roles.is_empty() => json!({"kind": "ref", "id": null}),
        FieldType::Ref => json!({"kind": "ref", "id": null, "role": null}),
        FieldType::Prose => json!({"kind": "prose", "value": null}),
        FieldType::String | FieldType::Asset | FieldType::External => json!({"kind": "string", "value": null}),
        FieldType::Enum | FieldType::Bool | FieldType::Date | FieldType::Number | FieldType::Scalar => {
            json!({"kind": "bare", "value": null})
        }
    }
}
