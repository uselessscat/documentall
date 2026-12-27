//! The definitions of the types while a batch of `dall schema apply` changes
//! them. The documents follow the changes that leave no doubt about what they
//! have to say: a new name, or a field that no longer exists.

use std::collections::{BTreeMap, BTreeSet};

use crate::adapters::workspace::{types_of, LoadedProject};
use crate::domain::format::{is_bare_token, serialize_file};
use crate::domain::identity::materialize_hash;
use crate::domain::model::{Diagnostic, Node, ParsedFile, Value};
use crate::domain::profile::{Profile, ProjectConfig, Registry, TypeDef};
use crate::domain::syntax::{
    is_canonical_name, is_user_name_segment, PROFILE_KINDS, PROFILE_KIND_CHECK, PROFILE_KIND_FIELD, PROFILE_KIND_TYPE,
};
use crate::operations::rename_field::FieldRename;
use crate::operations::rename_type::{definition_of, Place, TypeRename};
use crate::operations::work_file::{new_field, take_root, WorkFile};

type Rejected = Vec<Diagnostic>;

/// What an operation changes: `app::req`, its field `app::req.owner` or its
/// check `app::req._check.has_owner`.
#[derive(Clone, Copy)]
struct Address<'a> {
    kind: &'a str,
    /// Kind of node and name, if it is not the type itself.
    member: Option<(&'static str, &'a str)>,
}

impl<'a> Address<'a> {
    fn parse(id: &'a str) -> Self {
        match id.split_once('.') {
            None => Self { kind: id, member: None },
            Some((kind, rest)) => Self {
                kind,
                member: Some(match rest.strip_prefix("_check.") {
                    Some(name) => (PROFILE_KIND_CHECK, name),
                    None => (PROFILE_KIND_FIELD, rest),
                }),
            },
        }
    }
}

/// Where an operation puts a node among those of the same type.
#[derive(Clone, Copy)]
pub(super) enum Among<'a> {
    Start,
    End,
    After(&'a str),
}

pub(super) struct Definitions {
    files: Vec<WorkFile>,
    /// The types as the next operation has to name them, once they are read.
    profile: Profile,
    registry: Registry,
    is_read: bool,
    /// The types before the batch. If somebody renamed some by hand, also with
    /// the names that the documents still have.
    before: Profile,
    config: ProjectConfig,
}

fn reject(message: impl Into<String>, id: &str) -> Rejected {
    vec![Diagnostic::error("E-APPLY", message, "").on_node(id)]
}

/// Attributes that can be there more than once.
fn is_repeatable(node: &Node, key: &str) -> bool {
    match node.kind.as_str() {
        PROFILE_KIND_TYPE => key == "child",
        PROFILE_KIND_FIELD => ["values", "role", "target"].contains(&key),
        _ => ["when_value", "from"].contains(&key),
    }
}

/// The same name can be written with quotes or without them.
fn text_of(value: &Value) -> &str {
    match value {
        Value::String { value } | Value::Bare { value } | Value::Prose { value } => value,
        Value::Ref { id, .. } => id,
    }
}

/// A value without quotes, if it does not need them.
fn written(text: &str) -> Value {
    if is_bare_token(text) {
        Value::Bare { value: text.to_string() }
    } else {
        Value::String { value: text.to_string() }
    }
}

/// Change the nodes of the documents. `change` tells whether it did something.
fn change_nodes(documents: &mut [WorkFile], change: &mut impl FnMut(&mut Node) -> bool) {
    fn walk(node: &mut Node, change: &mut impl FnMut(&mut Node) -> bool) -> bool {
        let mut changed = change(node);
        if changed {
            materialize_hash(node);
        }
        for child in &mut node.children {
            changed |= walk(child, change);
        }
        changed
    }
    for file in documents {
        let mut changed = false;
        for root in file.roots_mut() {
            changed |= walk(root, change);
        }
        file.touched |= changed;
    }
}

fn nodes_of(documents: &[WorkFile]) -> Vec<&Node> {
    let mut nodes = Vec::new();
    for root in documents.iter().flat_map(WorkFile::roots) {
        root.walk(&mut nodes);
    }
    nodes
}

impl Definitions {
    pub fn of(project: &LoadedProject) -> Self {
        Self {
            files: project.profile_files.iter().map(WorkFile::of).collect(),
            profile: project.profile.clone(),
            registry: project.registry.clone(),
            is_read: true,
            before: project.profile.clone(),
            config: project.config.clone(),
        }
    }

    pub fn files(&self) -> &[WorkFile] {
        &self.files
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The types that the documents followed until now.
    pub fn before(&self) -> &Profile {
        &self.before
    }

    /// Read again the types that the operations changed. In the middle of a
    /// batch they can make no sense yet.
    pub fn read(&mut self) -> Result<(), Rejected> {
        if self.is_read {
            return Ok(());
        }
        let mut texts = BTreeMap::new();
        for file in &self.files {
            let parsed = ParsedFile {
                imports: file.imports.clone(),
                root: file.root.clone(),
                extra_roots: file.extra_roots.clone(),
            };
            let text = serialize_file(&parsed)
                .map_err(|message| vec![Diagnostic::error("E-APPLY", message, &file.path)])?;
            texts.insert(file.path.clone(), text);
        }
        (self.profile, self.registry) = types_of(&self.config, texts)?;
        self.is_read = true;
        Ok(())
    }

    fn touch(&mut self, index: usize) {
        self.files[index].touched = true;
        self.is_read = false;
    }

    /// The node of an address, with the index of its file.
    fn find(&mut self, id: &str) -> Result<(usize, &mut Node), Rejected> {
        let Address { kind, member } = Address::parse(id);
        let is_library = self.registry.std_types.contains(kind);
        let Some((index, node)) = definition_of(&mut self.files, kind) else {
            return Err(reject(
                if is_library {
                    format!("Type '{kind}' is of the standard library and cannot change")
                } else {
                    format!("Unknown type '{kind}'; `dall schema list` has their names")
                },
                id,
            ));
        };
        let Some((what, name)) = member else {
            return Ok((index, node));
        };
        let Some(position) = node.children.iter().position(|child| child.kind == what && child.id == name) else {
            let is_check = node.children.iter().any(|child| child.kind == PROFILE_KIND_CHECK && child.id == name);
            return Err(reject(
                if is_check {
                    format!("'{name}' is a check of '{kind}': its address is '{kind}._check.{name}'")
                } else {
                    format!("Type '{kind}' does not declare '{name}'; if it has it from another type, change it there")
                },
                id,
            ));
        };
        Ok((index, &mut node.children[position]))
    }

    /// Put a node among the others of its type.
    fn insert(owner: &mut Node, node: Node, place: Among, id: &str) -> Result<(), Rejected> {
        let position = match place {
            Among::Start => 0,
            Among::End => owner.children.len(),
            Among::After(sibling) => {
                let member = Address::parse(sibling).member;
                let found = owner.children.iter().position(|child| match member {
                    Some((what, name)) => child.kind == what && child.id == name,
                    None => child.id == sibling,
                });
                let Some(found) = found else {
                    return Err(reject(format!("'{sibling}' does not exist in '{}'", owner.id), id));
                };
                found + 1
            }
        };
        owner.children.insert(position, node);
        Ok(())
    }

    /// Add a type, in a file of its own or inside another one, or a field or
    /// check to a type.
    pub fn create(
        &mut self,
        what: &str,
        id: &str,
        parent: Option<&str>,
        path: Option<String>,
        place: Among,
        fields: Vec<(String, Value)>,
    ) -> Result<(), Rejected> {
        if !PROFILE_KINDS.contains(&what) {
            return Err(reject(format!("Invalid 'type' '{what}': a schema has {}", PROFILE_KINDS.join(", ")), id));
        }
        let mut node = Node {
            kind: what.to_string(),
            id: id.to_string(),
            components: Vec::new(),
            span: Default::default(),
            header_span: Default::default(),
            fields: fields.into_iter().map(|(key, value)| new_field(key, value)).collect(),
            children: Vec::new(),
            file: String::new(),
        };
        let Some(parent) = parent else {
            let Some(path) = path.filter(|_| what == PROFILE_KIND_TYPE) else {
                return Err(reject("create requires 'parent', or 'file' for a type of its own", id));
            };
            if !is_canonical_name(id) {
                return Err(reject(format!("Invalid type name '{id}'"), id));
            }
            if definition_of(&mut self.files, id).is_some() {
                return Err(reject(format!("Type '{id}' already exists"), id));
            }
            self.files.push(WorkFile::new(path, node));
            self.is_read = false;
            return Ok(());
        };
        // Its name, also if it comes with that of the type.
        let name = id
            .strip_prefix(parent)
            .and_then(|rest| rest.strip_prefix("::").or(rest.strip_prefix("._check.")).or(rest.strip_prefix('.')))
            .unwrap_or(id);
        if !is_user_name_segment(name) {
            return Err(reject(format!("Invalid name '{name}': expected [a-z][a-z0-9_]*"), id));
        }
        if Address::parse(parent).member.is_some() {
            return Err(reject(format!("The parent '{parent}' is not a type"), id));
        }
        node.id = name.to_string();
        let (index, owner) = self.find(parent)?;
        if owner.children.iter().any(|child| child.kind == what && child.id == name) {
            return Err(reject(format!("'{name}' already exists in '{parent}'"), id));
        }
        Self::insert(owner, node, place, id)?;
        self.touch(index);
        Ok(())
    }

    pub fn set(&mut self, id: &str, key: &str, value: Value) -> Result<(), Rejected> {
        let (index, node) = self.find(id)?;
        if is_repeatable(node, key) {
            return Err(reject(format!("'{key}' in '{id}' is repeatable and does not support set; use add/remove"), id));
        }
        match node.fields.iter_mut().find(|field| field.key == key) {
            Some(field) => field.value = value,
            None => node.fields.push(new_field(key, value)),
        }
        self.touch(index);
        Ok(())
    }

    pub fn add(&mut self, id: &str, key: &str, value: Value) -> Result<(), Rejected> {
        let (index, node) = self.find(id)?;
        let mut same = node.fields.iter().filter(|field| field.key == key).peekable();
        if same.peek().is_some() && !is_repeatable(node, key) {
            return Err(reject(format!("'{key}' in '{id}' already has a value; use set"), id));
        }
        if same.any(|field| text_of(&field.value) == text_of(&value)) {
            return Err(reject(format!("'{key}' in '{id}' already has '{}'", text_of(&value)), id));
        }
        node.fields.push(new_field(key, value));
        self.touch(index);
        Ok(())
    }

    pub fn remove(&mut self, id: &str, key: &str, value: Option<Value>) -> Result<(), Rejected> {
        let (index, node) = self.find(id)?;
        let before = node.fields.len();
        node.fields.retain(|field| {
            field.key != key || value.as_ref().is_some_and(|value| text_of(value) != text_of(&field.value))
        });
        if node.fields.len() == before {
            let what = value.as_ref().map_or(String::new(), |value| format!(" '{}'", text_of(value)));
            return Err(reject(format!("'{id}' does not have '{key}'{what}"), id));
        }
        self.touch(index);
        Ok(())
    }

    /// Change a value of a type, field or check. The documents follow the new
    /// name of a value of an enum and of a role.
    pub fn replace(
        &mut self,
        documents: &mut [WorkFile],
        id: &str,
        key: &str,
        old: &str,
        new: &str,
    ) -> Result<(), Rejected> {
        let is_field = Address::parse(id).member.is_some_and(|(what, _)| what == PROFILE_KIND_FIELD);
        let follows = is_field && ["values", "role"].contains(&key);
        let (index, node) = self.find(id)?;
        let has = |node: &Node, text: &str| node.fields.iter().any(|field| field.key == key && text_of(&field.value) == text);
        let (has_old, has_new) = (has(node, old), has(node, new));
        if old == new {
            return Ok(());
        }
        if has_old && has_new {
            return Err(reject(
                format!(
                    "'{key}' in '{id}' already has '{new}'. To join them, `remove` '{old}' here and `replace` it in the documents with `dall apply`"
                ),
                id,
            ));
        }
        // Somebody may have changed it by hand, and only the documents are left.
        if !has_old && !(follows && has_new) {
            return Err(reject(format!("'{id}' does not have '{key}' '{old}'"), id));
        }
        for field in node.fields.iter_mut().filter(|field| field.key == key && text_of(&field.value) == old) {
            field.value = match &field.value {
                Value::Bare { .. } if is_bare_token(new) => Value::Bare { value: new.to_string() },
                _ => Value::String { value: new.to_string() },
            };
        }
        if has_old {
            self.touch(index);
        }
        if follows {
            self.follow_value(documents, id, key, old, new)?;
        }
        Ok(())
    }

    /// The checks and the documents say the new name of a value or of a role.
    fn follow_value(
        &mut self,
        documents: &mut [WorkFile],
        id: &str,
        key: &str,
        old: &str,
        new: &str,
    ) -> Result<(), Rejected> {
        let Address { kind, member: Some((_, name)) } = Address::parse(id) else {
            return Ok(());
        };
        let has_it = |def: &&TypeDef| def.fields.get(name).is_some_and(|field| field.origin == kind);
        let affected: BTreeSet<String> = {
            // The names do not change, so the types as they were also say it.
            self.profile.types.iter().filter(|(_, def)| has_it(def)).map(|(kind, _)| kind.clone()).collect()
        };
        if key == "values" {
            for affected in &affected {
                let Some((index, node)) = definition_of(&mut self.files, affected) else { continue };
                let mut changed = false;
                for check in node.children.iter_mut().filter(|child| child.kind == PROFILE_KIND_CHECK) {
                    let is_about_it =
                        check.fields.iter().any(|field| field.key == "when_field" && text_of(&field.value) == name);
                    for field in check.fields.iter_mut().filter(|field| is_about_it && field.key == "when_value") {
                        if text_of(&field.value) == old {
                            field.value = written(new);
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.touch(index);
                }
            }
        }
        change_nodes(documents, &mut |node| {
            let mut changed = false;
            if !affected.contains(&node.kind) {
                return changed;
            }
            for field in node.fields.iter_mut().filter(|field| field.key == name) {
                match &mut field.value {
                    Value::Ref { role: Some(role), .. } if key == "role" && role == old => {
                        *role = new.to_string();
                        changed = true;
                    }
                    Value::Bare { value } | Value::String { value } if key == "values" && value == old => {
                        field.value = written(new);
                        changed = true;
                    }
                    _ => {}
                }
            }
            changed
        });
        Ok(())
    }

    /// Give another name to a type, field or check. `new_id` is its address or,
    /// for what is inside a type, only the name.
    pub fn rename(
        &mut self,
        documents: &mut [WorkFile],
        removed: &mut Vec<(String, String)>,
        id: &str,
        new_id: &str,
    ) -> Result<(), Rejected> {
        let Address { kind, member } = Address::parse(id);
        let Some((what, name)) = member else {
            return self.rename_type(documents, removed, kind, new_id, Place::Same);
        };
        let new = match Address::parse(new_id) {
            Address { kind: new_kind, member: Some((new_what, new)) } if new_kind == kind && new_what == what => new,
            Address { kind: new, member: None } => new,
            _ => return Err(reject(format!("'{new_id}' is not in '{kind}': a rename does not move it"), id)),
        };
        if new == name {
            return Ok(());
        }
        if what == PROFILE_KIND_FIELD {
            return self.rename_field(documents, kind, name, new);
        }
        if !is_user_name_segment(new) {
            return Err(reject(format!("Invalid name '{new}': expected [a-z][a-z0-9_]*"), id));
        }
        let (index, node) = self.find(id)?;
        node.id = new.to_string();
        self.touch(index);
        Ok(())
    }

    fn rename_field(&mut self, documents: &mut [WorkFile], kind: &str, old: &str, new: &str) -> Result<(), Rejected> {
        self.read()?;
        let nodes = nodes_of(documents);
        let in_use = self.profile.in_use(nodes.iter().map(|node| node.kind.as_str())).types.into_keys().collect();
        let is_written = |kind: &str, field: &str| {
            nodes.iter().any(|node| node.kind == kind && node.fields.iter().any(|found| found.key == field))
        };
        let rename = FieldRename::plan(&self.profile, &in_use, kind, old, new, is_written)
            .map_err(|message| reject(message, &format!("{kind}.{old}")))?;
        if rename.is_pending() {
            for file in &mut self.files {
                let mut changed = false;
                for root in file.roots_mut() {
                    changed |= rename.in_definition(root, None);
                }
                file.touched |= changed;
            }
            self.is_read = false;
        } else {
            for name in rename.affected() {
                let field = self.profile.types.get(name).and_then(|def| def.fields.get(new));
                if let (Some(field), Some(def)) = (field, self.before.types.get_mut(name)) {
                    def.fields.insert(old.to_string(), field.clone());
                }
            }
        }
        for file in documents {
            let mut changed = false;
            for root in file.roots_mut() {
                changed |= rename.in_document(root);
            }
            file.touched |= changed;
        }
        Ok(())
    }

    fn rename_type(
        &mut self,
        documents: &mut [WorkFile],
        removed: &mut Vec<(String, String)>,
        old: &str,
        new: &str,
        place: Place,
    ) -> Result<(), Rejected> {
        self.read()?;
        let has_documents = nodes_of(documents).iter().any(|node| node.kind == old);
        let rename = TypeRename::plan(&self.profile, old, new, place, has_documents)
            .map_err(|message| reject(message, old))?;
        if rename.is_pending() {
            rename
                .in_definitions(&self.registry, &mut self.files, removed)
                .map_err(|diagnostic| vec![diagnostic])?;
            self.is_read = false;
        } else {
            for (old, new) in rename.names() {
                if let Some(def) = self.profile.types.get(new) {
                    self.before.types.insert(old.clone(), def.clone());
                }
            }
        }
        for file in documents {
            rename.in_document(file);
        }
        Ok(())
    }

    /// Put a type inside another one, or in a file of its own. A field or a
    /// check only changes its place among those of its type.
    pub fn relocate(
        &mut self,
        documents: &mut [WorkFile],
        removed: &mut Vec<(String, String)>,
        id: &str,
        parent: Option<&str>,
        path: Option<&str>,
        place: Among,
    ) -> Result<(), Rejected> {
        let Address { kind, member } = Address::parse(id);
        let short = kind.rsplit("::").next().unwrap_or(kind);
        let owner = self.registry.local_owners.get(kind).cloned();
        match (parent, path) {
            (None, Some(path)) if member.is_none() => {
                // What was inside a type goes beside it.
                let new = match owner.as_deref().map(|owner| owner.rsplit_once("::")) {
                    None => kind.to_string(),
                    Some(Some((above, _))) => format!("{above}::{short}"),
                    Some(None) => short.to_string(),
                };
                self.rename_type(documents, removed, kind, &new, Place::File(path))
            }
            (Some(parent), None) if member.is_none() && owner.as_deref() != Some(parent) => {
                if !matches!(place, Among::End) {
                    return Err(reject("move of a type cannot use 'after' or 'position'", id));
                }
                let new = format!("{parent}::{short}");
                self.rename_type(documents, removed, kind, &new, Place::Inside(parent))
            }
            (Some(parent), None) if member.is_none() || parent == kind => {
                let (index, _) = self.find(id)?;
                let (what, name) = member.unwrap_or((PROFILE_KIND_TYPE, short));
                let (_, owner) = self.find(parent)?;
                let Some(position) = owner.children.iter().position(|child| child.kind == what && child.id == name) else {
                    return Err(reject(format!("'{id}' does not exist"), id));
                };
                let node = owner.children.remove(position);
                Self::insert(owner, node, place, id)?;
                self.touch(index);
                Ok(())
            }
            (Some(_), None) => Err(reject(
                "A field or check cannot go to another type, because its documents would lose it; create it there",
                id,
            )),
            _ => Err(reject("move requires 'parent' (a type) or, for a type, 'file' (a file of its own)", id)),
        }
    }

    /// Delete a type, field or check. The documents lose the field; those of a
    /// type that no longer exists stay as they are.
    pub fn delete(
        &mut self,
        documents: &mut [WorkFile],
        removed: &mut Vec<(String, String)>,
        id: &str,
    ) -> Result<(), Rejected> {
        self.find(id)?;
        let Address { kind, member } = Address::parse(id);
        if let Some((what, name)) = member {
            if what == PROFILE_KIND_FIELD {
                self.read()?;
                let has_it = |def: &&TypeDef| {
                    def.fields.get(name).is_some_and(|field| field.origin == kind)
                };
                let affected: BTreeSet<&str> =
                    self.profile.types.iter().filter(|(_, def)| has_it(def)).map(|(kind, _)| kind.as_str()).collect();
                change_nodes(documents, &mut |node| {
                    let before = node.fields.len();
                    if affected.contains(node.kind.as_str()) {
                        node.fields.retain(|field| field.key != name);
                    }
                    node.fields.len() != before
                });
            }
            let (index, owner) = self.find(kind)?;
            owner.children.retain(|child| child.kind != what || child.id != name);
            self.touch(index);
            return Ok(());
        }
        let inside = format!("{kind}::");
        let is_gone = |name: &str| name == kind || name.starts_with(&inside) && self.registry.is_local(name);
        for file in documents {
            let before = file.imports.len();
            file.imports.retain(|import| !is_gone(&import.path));
            file.touched |= file.imports.len() != before;
        }
        let (index, _) = self.find(id)?;
        self.is_read = false;
        if let Some(owner) = self.registry.local_owners.get(kind).cloned() {
            let short = kind.rsplit("::").next().unwrap_or(kind);
            let (index, owner) = self.find(&owner)?;
            owner.children.retain(|child| child.kind != PROFILE_KIND_TYPE || child.id != short);
            self.touch(index);
        } else {
            take_root(&mut self.files, removed, index, kind);
        }
        Ok(())
    }
}
