//! The new name of a field of a type: where it is declared, the checks that
//! name it and the documents that have it.

use std::collections::BTreeSet;

use crate::domain::identity::materialize_hash;
use crate::domain::model::{Node, Value};
use crate::domain::profile::{CheckDef, CheckKind, Profile, TypeDef};
use crate::domain::syntax::{PROFILE_KIND_CHECK, PROFILE_KIND_FIELD, PROFILE_KIND_TYPE};

/// A rename whose consequences are known.
pub(super) struct FieldRename<'a> {
    /// Type that declares the field.
    kind: &'a str,
    old: &'a str,
    new: &'a str,
    /// Types whose documents have the field: the one that declares it and those
    /// composed from it.
    affected: BTreeSet<String>,
    /// Type, name and key of the checks that name it.
    checks: BTreeSet<(String, String, &'static str)>,
    /// Whether the definition still has the old name.
    is_pending: bool,
}

/// Which keys of a check name the field.
fn keys_that_name(
    profile: &Profile,
    affected: &BTreeSet<String>,
    owner: &str,
    name: &str,
    check: &CheckDef,
    old: &str,
    in_use: &BTreeSet<String>,
) -> Result<Vec<&'static str>, String> {
    let mut keys = Vec::new();
    if affected.contains(owner) && check.when_field.as_deref() == Some(old) {
        keys.push("when_field");
    }
    if check.field.as_deref() != Some(old) {
        return Ok(keys);
    }
    if check.kind != CheckKind::Incoming {
        if affected.contains(owner) {
            keys.push("field");
        }
        return Ok(keys);
    }
    // The field of an `incoming` check is that of the documents that refer.
    let counted = profile.types.iter().filter(|(kind, def)| {
        def.fields.contains_key(old)
            && in_use.contains(*kind)
            && (check.from.is_empty() || check.from.iter().any(|from| profile.accepts(from, kind)))
    });
    let (renamed, others): (Vec<_>, Vec<_>) =
        counted.map(|(kind, _)| kind.as_str()).partition(|kind| affected.contains(*kind));
    if !renamed.is_empty() {
        if let Some(other) = others.first() {
            return Err(format!(
                "the check '{owner}.{name}' counts references in '{old}' of '{}' and also of '{other}', which keeps that name; limit it with 'from' first",
                renamed[0]
            ));
        }
        keys.push("field");
    }
    Ok(keys)
}

impl<'a> FieldRename<'a> {
    /// `in_use` are the types that count: the library has others with fields of
    /// any name that no document of the project has. `is_written` tells whether
    /// a document of a type has a field.
    pub fn plan(
        profile: &Profile,
        in_use: &BTreeSet<String>,
        kind: &'a str,
        old: &'a str,
        new: &'a str,
        is_written: impl Fn(&str, &str) -> bool,
    ) -> Result<Self, String> {
        let def = profile
            .types
            .get(kind)
            .ok_or_else(|| format!("Unknown type '{kind}'; `dall schema list` has their names"))?;
        let Some(field) = def.fields.get(old) else {
            // The definition was already changed by hand: its documents follow.
            let renamed = |def: &TypeDef| def.fields.get(new).is_some_and(|field| field.origin == kind);
            let affected: BTreeSet<String> = profile
                .types
                .iter()
                .filter(|(_, def)| renamed(def) && !def.fields.contains_key(old))
                .map(|(name, _)| name.clone())
                .collect();
            if affected.iter().any(|name| is_written(name, old)) {
                return Ok(Self { kind, old, new, affected, checks: BTreeSet::new(), is_pending: false });
            }
            return Err(format!("Field '{old}' does not exist in type '{kind}'"));
        };
        if field.origin != kind {
            return Err(format!(
                "Field '{old}' of '{kind}' is declared by '{}'; rename it in that type",
                field.origin
            ));
        }
        if def.file.is_none() {
            return Err(format!("Type '{kind}' is of the standard library, whose fields cannot be renamed"));
        }
        let is_key = new.starts_with(|first: char| first.is_ascii_lowercase())
            && new.chars().all(|other| other.is_ascii_lowercase() || other.is_ascii_digit() || other == '_');
        if !is_key {
            return Err(format!("Invalid field name '{new}': expected [a-z][a-z0-9_]*"));
        }
        let mut affected = BTreeSet::new();
        for (name, def) in &profile.types {
            if def.fields.get(old).is_some_and(|field| field.origin == kind) {
                if def.fields.contains_key(new) {
                    return Err(format!("Type '{name}' already has a field '{new}'"));
                }
                affected.insert(name.clone());
            }
        }
        let mut checks = BTreeSet::new();
        for (owner, def) in profile.types.iter().filter(|(_, def)| def.file.is_some()) {
            for (name, check) in def.checks.iter().filter(|(_, check)| check.origin == *owner) {
                for key in keys_that_name(profile, &affected, owner, name, check, old, in_use)? {
                    checks.insert((owner.clone(), name.clone(), key));
                }
            }
        }
        Ok(Self { kind, old, new, affected, checks, is_pending: true })
    }

    /// Rename it in the types as they were written. Returns whether some changed.
    pub fn in_definition(&self, node: &mut Node, owner: Option<&str>) -> bool {
        if node.kind != PROFILE_KIND_TYPE {
            return false;
        }
        let name = owner.map_or_else(|| node.id.clone(), |owner| format!("{owner}::{}", node.id));
        let mut changed = false;
        for child in &mut node.children {
            if child.kind == PROFILE_KIND_FIELD && name == self.kind && child.id == self.old {
                child.id = self.new.to_string();
                changed = true;
            } else if child.kind == PROFILE_KIND_CHECK {
                for field in &mut child.fields {
                    let names_it = self.checks.iter().any(|(owner, check, key)| {
                        *owner == name && *check == child.id && *key == field.key
                    });
                    if let (true, Value::String { value } | Value::Bare { value }) = (names_it, &mut field.value) {
                        *value = self.new.to_string();
                        changed = true;
                    }
                }
            } else {
                changed |= self.in_definition(child, Some(&name));
            }
        }
        changed
    }

    /// Rename it in a document and its children. Returns whether some changed.
    pub fn in_document(&self, node: &mut Node) -> bool {
        let mut changed = false;
        if self.affected.contains(&node.kind) {
            for field in node.fields.iter_mut().filter(|field| field.key == self.old) {
                field.key = self.new.to_string();
                changed = true;
            }
        }
        if changed {
            materialize_hash(node);
        }
        for child in &mut node.children {
            changed |= self.in_document(child);
        }
        changed
    }

    /// Whether the definition has to change, and not only the documents.
    pub fn is_pending(&self) -> bool {
        self.is_pending
    }

    /// Types whose documents have the field.
    pub fn affected(&self) -> impl Iterator<Item = &str> {
        self.affected.iter().map(String::as_str)
    }
}
