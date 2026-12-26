//! Which findings of a project are news after a change.
//!
//! A project can have thousands of pending warnings. Whoever changes a node
//! needs those that the change brings, and only how many there were already.

use std::collections::{BTreeMap, HashMap};

use crate::adapters::workspace::LoadedProject;
use crate::domain::identity::explicit_nid;
use crate::domain::model::Diagnostic;
use crate::operations::ack_index::{W_ACK_MISSING, W_ACK_VERSION, W_REF_STALE};

/// Diagnostics that are not shown, by code.
pub type Counts = BTreeMap<String, usize>;

pub fn count(diagnostics: &[Diagnostic]) -> Counts {
    let mut counts = Counts::new();
    for diagnostic in diagnostics {
        *counts.entry(diagnostic.code.clone()).or_default() += 1;
    }
    counts
}

/// What says that two findings are the same one: not where it is, nor what a
/// rename or an unrelated edit changes in its text.
type Key = (String, String, Option<String>, String);

fn keys(project: &LoadedProject, diagnostics: &[Diagnostic]) -> Vec<Key> {
    let mut nids: HashMap<&str, &str> = HashMap::new();
    for node in project.all_nodes() {
        nids.entry(node.id.as_str()).or_insert(explicit_nid(node).unwrap_or(&node.id));
    }
    let key = |diagnostic: &Diagnostic| {
        let node = diagnostic.node.as_deref();
        let who = node.map_or(diagnostic.file.as_str(), |id| nids.get(id).copied().unwrap_or(id));
        let what = match diagnostic.code.as_str() {
            // Their text has hashes, which any other change moves.
            W_ACK_MISSING | W_ACK_VERSION | W_REF_STALE => String::new(),
            _ => node.map_or_else(
                || diagnostic.message.clone(),
                |id| diagnostic.message.replace(&format!("'{id}'"), "''"),
            ),
        };
        (diagnostic.code.clone(), who.to_string(), diagnostic.field.clone(), what)
    };
    diagnostics.iter().map(key).collect()
}

/// Split what is found after a change into what it brings and what was there
/// already. `renamed` has the old and new IDs of the nodes that it renames.
pub fn introduced(
    before: (&LoadedProject, &[Diagnostic]),
    after: (&LoadedProject, Vec<Diagnostic>),
    renamed: &[(&str, &str)],
) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let mut known: HashMap<Key, usize> = HashMap::new();
    for mut key in keys(before.0, before.1) {
        for (old, new) in renamed {
            key.3 = key.3.replace(&format!("@{old} "), &format!("@{new} "));
        }
        *known.entry(key).or_default() += 1;
    }
    let keys = keys(after.0, &after.1);
    let (mut new, mut old) = (Vec::new(), Vec::new());
    for (diagnostic, key) in after.1.into_iter().zip(keys) {
        match known.get_mut(&key).filter(|left| **left > 0) {
            Some(left) => {
                *left -= 1;
                old.push(diagnostic);
            }
            None => new.push(diagnostic),
        }
    }
    (new, old)
}
