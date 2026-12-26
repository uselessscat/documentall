//! A file of the project while a batch changes it.

use crate::adapters::workspace::LoadedFile;
use crate::domain::model::{Diagnostic, Field, Import, Node, Span, Value};
use crate::domain::profile::{build_file_imports, Registry, USER_DIALECT};

#[derive(Clone)]
pub(super) struct WorkFile {
    pub path: String,
    /// Text on disk, empty if the batch creates it.
    pub original: String,
    pub imports: Vec<Import>,
    pub root: Node,
    pub extra_roots: Vec<Node>,
    pub touched: bool,
}

impl WorkFile {
    pub fn of(file: &LoadedFile) -> Self {
        Self {
            path: file.path.clone(),
            original: file.bytes.clone(),
            imports: file.imports.clone(),
            root: file.root.clone(),
            extra_roots: file.extra_roots.clone(),
            touched: false,
        }
    }

    /// A file that the batch creates.
    pub fn new(path: String, root: Node) -> Self {
        Self {
            path,
            original: String::new(),
            imports: Vec::new(),
            root,
            extra_roots: Vec::new(),
            touched: true,
        }
    }

    pub fn roots(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.root).chain(self.extra_roots.iter())
    }

    pub fn roots_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        std::iter::once(&mut self.root).chain(self.extra_roots.iter_mut())
    }

    /// Import a type that the file could not name otherwise: the library asks
    /// for it, and the name of another one can be taken there by an import.
    pub fn ensure_import(&mut self, registry: &Registry, kind: &str) -> Result<(), Diagnostic> {
        let names = build_file_imports(&self.path, "", &self.imports, registry, USER_DIALECT)
            .map_err(|mut errors| errors.remove(0))?;
        let is_std = kind.starts_with("_std::");
        if (!is_std || names.covers(kind)) && names.written_name(kind).is_some() {
            return Ok(());
        }
        let short = kind.rsplit("::").next().unwrap_or(kind);
        // Nor can the new name take that of a type of the project.
        let is_free = |name: &str| !names.local.contains_key(name) && !registry.types.contains(name);
        let alias = (!is_free(short)).then(|| {
            let first = if is_std { format!("std_{short}") } else { format!("{short}_1") };
            let base = if is_std { first.clone() } else { short.to_string() };
            std::iter::once(first)
                .chain((2..).map(|number| format!("{base}_{number}")))
                .find(|name| is_free(name))
                .unwrap_or_default()
        });
        self.imports.push(Import {
            path: kind.to_string(),
            alias,
            span: Span::default(),
        });
        Ok(())
    }
}

pub(super) fn new_field(key: impl Into<String>, value: Value) -> Field {
    Field {
        key: key.into(),
        value,
        span: Span::default(),
        key_span: Span::default(),
        value_span: Span::default(),
    }
}

/// Take a root out of its file. A file without nodes is deleted: `removed` has
/// the path and the content of those that were on disk.
pub(super) fn take_root(files: &mut Vec<WorkFile>, removed: &mut Vec<(String, String)>, index: usize, id: &str) -> Option<Node> {
    let file = &mut files[index];
    if let Some(position) = file.extra_roots.iter().position(|root| root.id == id) {
        file.touched = true;
        return Some(file.extra_roots.remove(position));
    }
    if file.root.id != id {
        return None;
    }
    file.touched = true;
    if !file.extra_roots.is_empty() {
        let next = file.extra_roots.remove(0);
        return Some(std::mem::replace(&mut file.root, next));
    }
    let file = files.remove(index);
    // A file created earlier in the same batch never existed on disk, so
    // removing it is not a filesystem deletion nor a diff.
    if !file.original.is_empty() {
        removed.push((file.path, file.original));
    }
    Some(file.root)
}
