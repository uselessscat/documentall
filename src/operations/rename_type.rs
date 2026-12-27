//! The new name of a type: its definition, which can go inside another type or
//! out of it, the types that name it and its documents.

use std::collections::BTreeMap;

use crate::domain::identity::materialize_hash;
use crate::domain::model::{Diagnostic, Field, Node, Value};
use crate::domain::profile::{
    build_file_imports, resolve_type_name, FileImports, Profile, Registry, USER_DIALECT,
};
use crate::domain::syntax::{is_canonical_name, PROFILE_KIND_TYPE, RESERVED_NAMESPACE};
use crate::operations::work_file::{new_field, take_root, WorkFile};

/// Where the definition of a renamed type goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place<'a> {
    Same,
    /// Inside another type.
    Inside(&'a str),
    /// A new file, by its path.
    File(&'a str),
}

/// A rename whose consequences are known.
pub(super) struct TypeRename<'a> {
    old: &'a str,
    new: &'a str,
    place: Place<'a>,
    /// Type that has the definition inside, now and afterwards.
    from: Option<String>,
    into: Option<String>,
    /// Old and new name of the type and of those inside it.
    names: BTreeMap<String, String>,
    /// Whether the definition still has the old name.
    is_pending: bool,
}

fn is_under(name: &str, owner: &str) -> bool {
    name.strip_prefix(owner).is_some_and(|rest| rest.starts_with("::"))
}

fn full_name(node: &Node, owner: Option<&str>) -> String {
    owner.map_or_else(|| node.id.clone(), |owner| format!("{owner}::{}", node.id))
}

/// Names of types that a definition writes, except those of the types inside.
fn written_names(node: &mut Node) -> impl Iterator<Item = &mut String> {
    fn of<'n>(field: &'n mut Field, keys: &[&str]) -> Option<&'n mut String> {
        match &mut field.value {
            Value::String { value } | Value::Bare { value } if keys.contains(&field.key.as_str()) && value != "*" => {
                Some(value)
            }
            _ => None,
        }
    }
    let inside = node.children.iter_mut().filter(|child| child.kind != PROFILE_KIND_TYPE);
    node.components
        .iter_mut()
        .map(|component| &mut component.name)
        .chain(node.fields.iter_mut().filter_map(|field| of(field, &["child"])))
        .chain(inside.flat_map(|child| child.fields.iter_mut().filter_map(|field| of(field, &["target", "child", "from"]))))
}

/// The definition of `name`, whose owner is `owner`, at any depth.
fn find_definition<'n>(node: &'n mut Node, owner: Option<&str>, name: &str) -> Option<&'n mut Node> {
    let own = full_name(node, owner);
    if own == name {
        return Some(node);
    }
    if !is_under(name, &own) {
        return None;
    }
    node.children
        .iter_mut()
        .filter(|child| child.kind == PROFILE_KIND_TYPE)
        .find_map(|child| find_definition(child, Some(&own), name))
}

pub(super) fn definition_of<'n>(files: &'n mut [WorkFile], name: &str) -> Option<(usize, &'n mut Node)> {
    files.iter_mut().enumerate().find_map(|(index, file)| {
        file.roots_mut().find_map(|root| find_definition(root, None, name)).map(|node| (index, node))
    })
}

/// Write the types that a definition names by their whole name.
fn name_in_full(node: &mut Node, imports: &FileImports, registry: &Registry) {
    for written in written_names(node) {
        if let Ok(kind) = resolve_type_name(written, imports, registry, false) {
            *written = kind;
        }
    }
    for child in node.children.iter_mut().filter(|child| child.kind == PROFILE_KIND_TYPE) {
        name_in_full(child, imports, registry);
    }
}

fn imports_of(file: &WorkFile, registry: &Registry) -> Result<FileImports, Diagnostic> {
    build_file_imports(&file.path, "", &file.imports, registry, USER_DIALECT).map_err(|mut errors| errors.remove(0))
}

impl<'a> TypeRename<'a> {
    /// `has_documents` tells whether some document says that it is of type `old`.
    pub fn plan(profile: &Profile, old: &'a str, new: &'a str, place: Place<'a>, has_documents: bool) -> Result<Self, String> {
        let is_std = |name: &str| name.split("::").next() == Some(RESERVED_NAMESPACE);
        if is_std(old) {
            return Err(format!("Type '{old}' is of the standard library and cannot change"));
        }
        if !is_canonical_name(new) || new.split("::").any(|part| part.starts_with('_')) {
            return Err(format!("Invalid type name '{new}'"));
        }
        if is_under(new, old) || place == Place::Inside(old) {
            return Err(format!("Type '{old}' cannot be inside itself"));
        }
        let known = profile.types.get(old);
        let exists = profile.types.contains_key(new);
        if known.is_some() && exists && old != new {
            return Err(format!(
                "Type '{new}' already exists; to join them, change each document of '{old}' with 'retype' of `dall apply`"
            ));
        }
        if known.is_none() && !(exists && has_documents) {
            return Err(format!("Unknown type '{old}'; `dall schema list` has their names"));
        }
        // The definition has already been moved by hand: its documents follow.
        let (now, is_pending) = if known.is_some() { (old, true) } else { (new, false) };
        let is_inside = |name: &str| {
            let mut above = profile.types.get(name).and_then(|def| def.owner.as_deref());
            while let Some(owner) = above.filter(|owner| *owner != now) {
                above = profile.types.get(owner).and_then(|def| def.owner.as_deref());
            }
            above.is_some()
        };
        let names = profile
            .types
            .keys()
            .filter(|name| *name == now || is_inside(name))
            .map(|name| &name[now.len()..])
            .map(|rest| (format!("{old}{rest}"), format!("{new}{rest}")))
            .collect();
        let from = known.and_then(|def| def.owner.clone());
        let into = match place {
            Place::Same => from.clone(),
            Place::Inside(owner) => match profile.types.get(owner) {
                Some(def) if def.file.is_some() => Some(owner.to_string()),
                Some(_) => return Err(format!("Type '{owner}' is of the standard library and cannot change")),
                None => return Err(format!("Unknown type '{owner}'; `dall schema list` has their names")),
            },
            Place::File(_) => None,
        };
        let above = new.rsplit_once("::").map(|(above, _)| above);
        if is_pending && above.is_some_and(|above| profile.types.contains_key(above)) && above != into.as_deref() {
            return Err(format!(
                "'{new}' is the name of a type inside '{}': to put it there use 'move' with 'parent'",
                above.unwrap_or_default()
            ));
        }
        if let Some(owner) = into.as_deref().filter(|owner| is_pending && above != Some(owner)) {
            return Err(format!("Type '{old}' is inside '{owner}' and so has to be its name; to take it out use 'move' with 'file'"));
        }
        Ok(Self { old, new, place, from, into, names, is_pending })
    }

    /// Whether the definition has to change, and not only the documents.
    pub fn is_pending(&self) -> bool {
        self.is_pending
    }

    /// Old and new name of the type and of those inside it.
    pub fn names(&self) -> &BTreeMap<String, String> {
        &self.names
    }

    /// A type inside another one can only be named from there.
    fn is_visible_from(&self, kind: &str) -> bool {
        self.into.as_deref().is_none_or(|owner| kind == owner || is_under(kind, owner))
    }

    /// Change the names that a type and those inside it write.
    fn in_names(&self, node: &mut Node, owner: Option<&str>, imports: &FileImports, registry: &Registry) -> bool {
        let old_name = full_name(node, owner);
        let name = self.names.get(&old_name).unwrap_or(&old_name);
        let new_name = |written: &str| {
            let kind = resolve_type_name(written, imports, registry, false).ok()?;
            self.names.get(&kind)
        };
        let before = node.fields.len();
        // The owner accepts what it has inside without saying it, and for the
        // others it no longer exists.
        let is_implicit = self.from != self.into
            && (self.into.as_ref() == Some(name) || !self.is_visible_from(name));
        node.fields.retain(|field| match &field.value {
            Value::String { value } | Value::Bare { value } if field.key == "child" && is_implicit => {
                new_name(value).is_none_or(|new| new != self.new)
            }
            _ => true,
        });
        let mut changed = node.fields.len() != before;
        for written in written_names(node) {
            if let Some(new) = new_name(written) {
                *written = new.clone();
                changed = true;
            }
        }
        for child in node.children.iter_mut().filter(|child| child.kind == PROFILE_KIND_TYPE) {
            changed |= self.in_names(child, Some(&old_name), imports, registry);
        }
        changed
    }

    /// Change the types as they were written. `registry` has the old names.
    pub fn in_definitions(
        &self,
        registry: &Registry,
        files: &mut Vec<WorkFile>,
        removed: &mut Vec<(String, String)>,
    ) -> Result<(), Diagnostic> {
        if self.place != Place::Same {
            // What it names has to mean the same in another file.
            if let Some((index, _)) = definition_of(files, self.old) {
                let imports = imports_of(&files[index], registry)?;
                if let Some((_, node)) = definition_of(files, self.old) {
                    name_in_full(node, &imports, registry);
                }
            }
        }
        for file in files.iter_mut() {
            let imports = imports_of(file, registry)?;
            let mut changed = false;
            for root in file.roots_mut() {
                changed |= self.in_names(root, None, &imports, registry);
            }
            if changed && imports.local.get(self.new).is_some_and(|other| other != self.old) {
                return Err(self.taken(&file.path));
            }
            file.touched |= changed;
            self.in_imports(file);
        }
        let short = self.new.rsplit("::").next().unwrap_or(self.new);
        let name = if self.into.is_some() { short } else { self.new };
        if self.place == Place::Same {
            if let Some((index, node)) = definition_of(files, self.old) {
                node.id = name.to_string();
                files[index].touched = true;
            }
            return Ok(());
        }
        let Some(mut moved) = self.take(files, removed) else {
            return Ok(());
        };
        moved.id = name.to_string();
        match self.place {
            Place::File(path) => {
                let mut file = WorkFile::new(path.to_string(), moved);
                let mut root = file.root.clone();
                self.bring_names(&mut root, registry, &mut file)?;
                file.root = root;
                files.push(file);
            }
            _ => {
                let owner = self.into.as_deref().unwrap_or_default();
                let Some((index, _)) = definition_of(files, owner) else {
                    return Ok(());
                };
                self.bring_names(&mut moved, registry, &mut files[index])?;
                files[index].touched = true;
                if let Some((_, owner)) = definition_of(files, owner) {
                    owner.children.push(moved);
                }
            }
        }
        Ok(())
    }

    fn taken(&self, path: &str) -> Diagnostic {
        let message = format!("In this file '{}' is already the name of another type, by one of its imports", self.new);
        Diagnostic::error("E-APPLY", message, path)
    }

    /// Take the definition out of where it is. The type that had it inside
    /// still accepts it, now by its name.
    fn take(&self, files: &mut Vec<WorkFile>, removed: &mut Vec<(String, String)>) -> Option<Node> {
        let (index, _) = definition_of(files, self.old)?;
        match &self.from {
            None => take_root(files, removed, index, self.old),
            Some(from) => {
                let (_, owner) = definition_of(files, from)?;
                let position = owner
                    .children
                    .iter()
                    .position(|child| child.kind == PROFILE_KIND_TYPE && full_name(child, Some(from)) == self.old)?;
                let taken = owner.children.remove(position);
                if self.is_visible_from(from) {
                    owner.fields.push(new_field("child", Value::Bare { value: self.new.to_string() }));
                }
                files[index].touched = true;
                Some(taken)
            }
        }
    }

    /// Write the names of a definition so that they mean the same in `file`.
    fn bring_names(&self, moved: &mut Node, registry: &Registry, file: &mut WorkFile) -> Result<(), Diagnostic> {
        let mut pending = vec![moved];
        while let Some(node) = pending.pop() {
            for written in written_names(node) {
                if written.starts_with(RESERVED_NAMESPACE) {
                    file.ensure_import(registry, written)?;
                } else if imports_of(file, registry)?.local.get(written.as_str()).is_some_and(|other| other != written) {
                    return Err(self.taken(&file.path));
                }
            }
            pending.extend(node.children.iter_mut().filter(|child| child.kind == PROFILE_KIND_TYPE));
        }
        Ok(())
    }

    /// The types of the project can be named without an import.
    fn in_imports(&self, file: &mut WorkFile) {
        let before = file.imports.len();
        file.imports.retain(|import| !self.names.contains_key(&import.path));
        file.touched |= file.imports.len() != before;
    }

    /// Change the type of the nodes of a document.
    pub fn in_document(&self, file: &mut WorkFile) {
        fn walk(rename: &TypeRename, node: &mut Node) -> bool {
            let mut changed = false;
            if let Some(kind) = rename.names.get(&node.kind) {
                node.kind = kind.clone();
                materialize_hash(node);
                changed = true;
            }
            for child in &mut node.children {
                changed |= walk(rename, child);
            }
            changed
        }
        self.in_imports(file);
        let mut changed = false;
        for root in file.roots_mut() {
            changed |= walk(self, root);
        }
        file.touched |= changed;
    }
}
