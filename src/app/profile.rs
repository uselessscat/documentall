//! Profile scope: `schema` inspection, of everything or of some types.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use crate::adapters::workspace::load_project;
use crate::contract::profile_schema_json;
use crate::domain::model::Diagnostic;
use crate::domain::profile::Profile;
use crate::operations::{query, validate};

use super::{prepare_root, Outcome};

/// Types asked for by their whole name or, if only one has it, by the last
/// segment. A type of the standard library is found although nothing uses it.
fn select(profile: &Profile, wanted: &[String]) -> Result<Profile, Diagnostic> {
    let mut types = BTreeMap::new();
    for name in wanted {
        let short = |known: &&String| known.rsplit("::").next() == Some(name.as_str());
        let found: Vec<&String> = match profile.types.get_key_value(name) {
            Some((known, _)) => vec![known],
            None => profile.types.keys().filter(short).collect(),
        };
        let [known] = found[..] else {
            let message = if found.is_empty() {
                format!("Unknown type '{name}': `dall schema list` has their names")
            } else {
                let names: Vec<&str> = found.iter().map(|known| known.as_str()).collect();
                format!("Several types are called '{name}': {}", names.join(", "))
            };
            return Err(Diagnostic::error("E-NOT-FOUND", message, ""));
        };
        types.insert(known.clone(), profile.types[known].clone());
    }
    Ok(Profile { types, ..profile.clone() })
}

/// `wanted` limits it to those types and `list` to the name and label of each.
pub fn schema(base_root: &Path, wanted: &[String], list: bool) -> Outcome {
    inspect(base_root, wanted, list, false)
}

pub fn template(base_root: &Path, name: String) -> Outcome {
    inspect(base_root, &[name], false, true)
}

fn inspect(base_root: &Path, wanted: &[String], list: bool, template: bool) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    if let Some(missing) = validate::missing_start(&project) {
        let revision = query::project_revision(&project);
        return Outcome::domain_failure(vec![missing], Some(revision));
    }
    let revision = Some(query::project_revision(&project));
    if list {
        let profile = project.profile_in_use();
        let types: BTreeMap<_, _> = profile.types.iter().map(|(name, def)| (name, &def.label)).collect();
        return Outcome::success(json!({ "types": types }), Vec::new(), revision);
    }
    let profile = if wanted.is_empty() { Ok(project.profile_in_use()) } else { select(&project.profile, wanted) };
    match profile {
        Ok(profile) if template => {
            let (name, def) = profile.types.first_key_value().expect("one requested type");
            let fields: BTreeMap<_, _> = def
                .fields
                .iter()
                .map(|(key, field)| {
                    let value = crate::operations::migration::to_fill(field);
                    (key, if field.many { json!([value]) } else { value })
                })
                .collect();
            let mut op = json!({"op":"create","type":name,"id":null,"fields":fields});
            op[if def.owner.is_some() { "parent" } else { "file" }] = json!(null);
            Outcome::success(json!({"ops":[op]}), Vec::new(), revision)
        }
        Ok(profile) => Outcome::success(profile_schema_json(&profile), Vec::new(), revision),
        Err(unknown) => Outcome::domain_failure(vec![unknown], revision),
    }
}
