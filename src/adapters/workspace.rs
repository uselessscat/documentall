//! Workspace adapter: project loading, source discovery, path confinement
//! and the deterministic project revision manifest.
//!
//! This is the concrete filesystem boundary for reading a documentall project.
//! Operations and the application layer receive the resulting [`LoadedProject`]
//! instead of walking the filesystem themselves.
//!
//! v2 has no reserved profile directory: every `.dall` file under the root is
//! scanned and classified by its root kind (`_type` is a profile
//! definition, anything else is a document). YAML sources hold documents.
//! Project configuration lives in `documentall.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::adapters::fs_store::FileChange;
use crate::domain::evidence::{parse_link, Evidence, Strategies, Strategy, StrategyConfig, StrategyKind};
use crate::domain::format::serialize_file;
use crate::domain::identity::{RESERVED_ACK, RESERVED_FLAG, RESERVED_TEST};
use crate::domain::mentions::mentions;
use crate::domain::model::{Diagnostic, LineIndex, Field, Import, Node, ParsedFile, Span, Value};
use crate::domain::profile::{
    assemble_profile, build_file_imports, build_registry, load_stdlib_definitions, parse_config,
    parse_definition_file, resolve_type_name, DefinitionFile, FileImports, Profile,
    ProjectConfig, Registry, ResolveError, CONFIG_FILE, USER_DIALECT,
};
use crate::domain::source::DocumentFormat;
use crate::domain::syntax::{
    starts_with_profile_kind, MAX_FILE_BYTES, PROFILE_KIND_CHECK,
    PROFILE_KIND_FIELD, PROFILE_KIND_TYPE,
};
use crate::domain::testcode::language_of;

const MAX_DIR_DEPTH: usize = 64;

/// A file whose name cannot be written in the project nor in its outputs.
pub const E_FILE_NAME: &str = "E-FILE-NAME";

#[derive(Clone, Debug, Serialize)]
pub struct LoadedFile {
    pub path: String,
    pub bytes: String,
    pub imports: Vec<Import>,
    pub root: Node,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_roots: Vec<Node>,
}

impl LoadedFile {
    pub fn roots(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.root).chain(self.extra_roots.iter())
    }

    pub fn roots_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        std::iter::once(&mut self.root).chain(self.extra_roots.iter_mut())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LoadedProject {
    pub root_dir: PathBuf,
    pub profile: Profile,
    pub config: ProjectConfig,
    pub config_path: String,
    pub config_bytes: String,
    pub profile_files: Vec<LoadedFile>,
    pub files: Vec<LoadedFile>,
    /// Logical trees only when the physical roots differ from them.
    #[serde(skip)]
    pub forest: Option<Vec<Node>>,
    /// What `_test` can point to, by strategy.
    pub tests: Strategies,
    /// Names that documents can use, to read edited documents by the same rules.
    #[serde(skip)]
    pub registry: Registry,
    /// Digests of the files that documents give as evidence, by strategy and
    /// target. They are read once, so every result of an operation agrees.
    #[serde(skip)]
    pub file_digests: BTreeMap<(String, String), Option<String>>,
    /// Text of the files that a change writes, or `None` if it deletes them:
    /// whoever reads a file of the project sees it as it will be.
    #[serde(skip)]
    pub pending: BTreeMap<String, Option<String>>,
    /// What its export says, when the project was read from one.
    #[serde(skip)]
    pub exported: Option<Exported>,
}

/// What cannot be computed again from an export, because the tests, the
/// reports and the files that it is about are not in it.
#[derive(Clone, Debug, Default)]
pub struct Exported {
    /// By ID.
    pub nodes: BTreeMap<String, ExportedNode>,
    /// Every finding of the project.
    pub diagnostics: Vec<Diagnostic>,
    /// Those that are checks that fail: node and message.
    pub gaps: BTreeSet<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct ExportedNode {
    pub evidence: Vec<Evidence>,
    pub subtree_hash: String,
    /// Its `_ack` has the previous version of the hash.
    pub outdated: bool,
}

/// A file as the project has it, or as it will after a change.
enum Located<'a> {
    Pending(Option<&'a str>),
    Disk(PathBuf),
}

impl Located<'_> {
    fn read(self) -> Option<Vec<u8>> {
        match self {
            Self::Pending(text) => text.map(|text| text.as_bytes().to_vec()),
            Self::Disk(file) => fs::read(file).ok(),
        }
    }
}

impl LoadedProject {
    /// The project that `load_project` would read once `changes` are written:
    /// every file goes through the same rules, with the bytes that it will have.
    /// The code of the tests and the reports are not read again.
    pub fn with_changes(&self, changes: &[FileChange]) -> Result<Self, Vec<Diagnostic>> {
        let mut config = self.config_bytes.clone();
        let mut texts: BTreeMap<String, String> = self
            .files
            .iter()
            .chain(&self.profile_files)
            .map(|file| (file.path.clone(), file.bytes.clone()))
            .collect();
        let mut pending = self.pending.clone();
        for change in changes {
            pending.insert(change.path.clone(), change.after.clone());
            match &change.after {
                Some(text) if change.path == self.config_path => config = text.clone(),
                Some(text) => drop(texts.insert(change.path.clone(), text.clone())),
                None => drop(texts.remove(&change.path)),
            }
        }
        let sources = ProjectSources {
            config: Some(config),
            files: texts.into_iter().map(|(path, text)| (path, text.into_bytes())).collect(),
            pending,
            tests: Some(self.tests.clone()),
        };
        let mut project = build_project(&self.root_dir, sources, Vec::new())?;
        project.file_digests = self.file_digests.clone();
        project.forget_changed_evidence();
        project.read_evidence();
        Ok(project)
    }

    /// Canonical text of a document, whose types are in canonical form. A type
    /// keeps its alias where its own name is that of another type.
    pub fn document_text(&self, path: &str, file: ParsedFile) -> Result<String, String> {
        document_text(&self.registry, path, file)
    }

    /// Where `path`, inside `base`, really is, without following links out of
    /// it. With its name in the project, if it is of the project.
    fn locate(&self, base: &Path, path: &str) -> Option<(Option<String>, Located<'_>)> {
        // A change can also create the folder.
        let base = base.canonicalize().ok().or_else(|| real_parent(base))?;
        let file = base.join(path);
        let (file, exists) = match file.canonicalize() {
            Ok(file) => (file, true),
            // It can still be a file that a change creates, in folders that
            // do not exist either.
            Err(_) => (real_parent(&file)?, false),
        };
        if !file.starts_with(&base) {
            return None;
        }
        let root = self.root_dir.canonicalize().ok()?;
        let name = file.strip_prefix(root).ok().and_then(portable);
        let found = match name.as_ref().and_then(|name| self.pending.get(name)) {
            Some(after) => Located::Pending(after.as_deref()),
            None if exists && file.is_file() => Located::Disk(file),
            None => return None,
        };
        Some((name, found))
    }

    /// Digest of a file given as evidence. A file of the project counts by what
    /// it says: neither its format, nor what was acknowledged or flagged in it.
    /// Otherwise acknowledging a document would change what others, or itself,
    /// have to read.
    fn evidence_digest(&self, base: &Path, path: &str) -> Option<String> {
        let (name, found) = self.locate(base, path)?;
        let bytes = found.read()?;
        let said = name.and_then(|name| self.said_by(&name)).map(String::into_bytes);
        Some(hex::encode(&Sha256::digest(said.unwrap_or(bytes))[..16]))
    }

    fn said_by(&self, path: &str) -> Option<String> {
        let parsed = |file: &LoadedFile| ParsedFile {
            imports: file.imports.clone(),
            root: file.root.clone(),
            extra_roots: file.extra_roots.clone(),
        };
        if let Some(file) = self.profile_files.iter().find(|file| file.path == path) {
            return serialize_file(&parsed(file)).ok();
        }
        let mut file = parsed(self.files.iter().find(|file| file.path == path)?);
        let mut pending: Vec<&mut Node> = std::iter::once(&mut file.root).chain(&mut file.extra_roots).collect();
        while let Some(node) = pending.pop() {
            node.fields.retain(|field| field.key != RESERVED_ACK && field.key != RESERVED_FLAG);
            pending.extend(&mut node.children);
        }
        serialize_file(&with_written_types(&self.registry, path, file).ok()?).ok()
    }

    fn locate_asset(&self, raw: &str) -> Option<Located<'_>> {
        self.locate(&self.root_dir, &asset_path(raw)?).map(|(_, found)| found)
    }

    /// Size of an asset, or `None` if the project does not have it.
    pub fn asset_size(&self, raw: &str) -> Option<u64> {
        match self.locate_asset(raw)? {
            Located::Pending(text) => text.map(|text| text.len() as u64),
            Located::Disk(file) => fs::metadata(file).ok().map(|metadata| metadata.len()),
        }
    }

    pub fn read_asset(&self, raw: &str) -> Option<Vec<u8>> {
        self.locate_asset(raw)?.read()
    }

    /// What the project declares or uses, for every output.
    pub fn profile_in_use(&self) -> Profile {
        self.profile
            .in_use(self.all_nodes().into_iter().map(|node| node.kind.as_str()))
    }

    /// Every well-formed `_test` of a node: strategy, its name and the target.
    fn links<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = (&'a Strategy, &'a str, &'a str)> {
        let declared = self.profile.types.get(&node.kind).map_or(&[][..], |def| &def.tests);
        node.fields
            .iter()
            .filter(|field| field.key == RESERVED_TEST)
            .filter_map(move |field| match &field.value {
                Value::String { value } => {
                    let (name, target) = parse_link(value, declared).ok()?;
                    Some((self.tests.get(name)?, name, target))
                }
                _ => None,
            })
    }

    /// Read the files given as evidence that were not read yet.
    fn read_evidence(&mut self) {
        let mut digests = std::mem::take(&mut self.file_digests);
        for node in self.all_nodes() {
            for (strategy, name, target) in self.links(node) {
                if strategy.config.kind == StrategyKind::File {
                    digests
                        .entry((name.to_string(), target.to_string()))
                        .or_insert_with(|| self.evidence_digest(&self.root_dir.join(&strategy.config.root), target));
                }
            }
        }
        self.file_digests = digests;
    }

    /// Evidence that is a file of the project changes with it.
    fn forget_changed_evidence(&mut self) {
        let mut digests = std::mem::take(&mut self.file_digests);
        digests.retain(|(name, target), _| {
            self.tests.get(name).is_some_and(|strategy| {
                let found = self.locate(&self.root_dir.join(&strategy.config.root), target);
                !matches!(found, Some((_, Located::Pending(_))))
            })
        });
        self.file_digests = digests;
    }

    /// What every well-formed `_test` of a node points to.
    pub fn evidence(&self, node: &Node) -> Vec<Evidence> {
        if let Some(exported) = &self.exported {
            return exported.nodes.get(&node.id).map(|found| found.evidence.clone()).unwrap_or_default();
        }
        self.links(node)
            .map(|(strategy, name, target)| {
                strategy.evidence(name, target, |path| {
                    self.file_digests.get(&(name.to_string(), path.to_string())).cloned().flatten()
                })
            })
            .collect()
    }

    /// IDs that a field mentions in its text, in textual order.
    pub fn mentions<'a>(&self, node: &Node, field: &'a Field) -> Vec<&'a str> {
        match &field.value {
            Value::Prose { value } | Value::String { value }
                if self.profile.has_mentions(&node.kind, &field.key) =>
            {
                mentions(value)
            }
            _ => Vec::new(),
        }
    }

    pub fn roots(&self) -> impl Iterator<Item = &Node> {
        self.forest.iter().flatten().chain(
            self.files
                .iter()
                .take(if self.forest.is_none() { self.files.len() } else { 0 })
                .flat_map(LoadedFile::roots),
        )
    }

    pub fn all_nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        for root in self.roots() {
            root.walk(&mut out);
        }
        out
    }

    pub fn find_node(&self, id: &str) -> Option<&Node> {
        self.roots().find_map(|root| root.find(id))
    }

    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        self.roots().find_map(|root| root.parent_of(id))
    }
}

/// Canonical text of a document with the names of `registry`.
pub fn document_text(registry: &Registry, path: &str, file: ParsedFile) -> Result<String, String> {
    let format = DocumentFormat::from_path(path).ok_or_else(|| format!("unknown document format for '{path}'"))?;
    format.serialize(&with_written_types(registry, path, file)?)
}

fn with_written_types(registry: &Registry, path: &str, mut file: ParsedFile) -> Result<ParsedFile, String> {
    let names = build_file_imports(path, "", &file.imports, registry, USER_DIALECT).map_err(|errors| {
        errors.into_iter().map(|error| error.message).collect::<Vec<_>>().join("; ")
    })?;
    let mut pending: Vec<&mut Node> = std::iter::once(&mut file.root).chain(&mut file.extra_roots).collect();
    while let Some(node) = pending.pop() {
        if node.is_child_link() { continue; }
        node.kind = names
            .written_name(&node.kind)
            .ok_or_else(|| format!("in this file '{}' is the name of another type; import it with an alias", node.kind))?
            .to_string();
        pending.extend(&mut node.children);
    }
    Ok(file)
}

/// `path` through the folders that really exist, without its links.
fn real_parent(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let parent = parent.canonicalize().ok().or_else(|| real_parent(parent))?;
    Some(parent.join(path.file_name()?))
}

/// A relative path as the project names its files, if it can be written so.
fn portable(path: &Path) -> Option<String> {
    let names: Option<Vec<&str>> = path.iter().map(|name| name.to_str()).collect();
    names.map(|names| names.join("/"))
}

fn relative_display(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Hidden folders and those of build tools are never read.
fn is_skipped(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "node_modules")
}

/// Why `load_project` would not find a new document at `path`, if so.
pub fn unreachable_document(root: &Path, path: &Path) -> Option<String> {
    let names: Vec<_> = path.iter().map(|name| name.to_string_lossy()).collect();
    if names.iter().any(|name| is_skipped(name)) {
        return Some(
            "path components starting with '.' and 'target'/'node_modules' are not loaded by the engine"
                .to_string(),
        );
    }
    if !names.last().is_some_and(|name| DocumentFormat::from_path(name).is_some()) {
        return Some("document files must end with '.dall' or '.dall.yml'".to_string());
    }
    if names.len() - 1 > MAX_DIR_DEPTH {
        return Some(format!("documents under more than {MAX_DIR_DEPTH} folders are not loaded by the engine"));
    }
    let blocked = path.ancestors().skip(1).find(|folder| {
        fs::symlink_metadata(root.join(folder)).is_ok_and(|found| !found.is_dir())
            && !folder.as_os_str().is_empty()
    })?;
    Some(format!("'{}' is a link or a file, and only folders are searched", relative_display(blocked)))
}

fn collect_source_files(
    dir: &Path,
    base: &Path,
    depth: usize,
    out: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    if depth > MAX_DIR_DEPTH {
        return Ok(());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?);
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if depth >= MAX_DIR_DEPTH {
                continue;
            }
            if is_skipped(&name) {
                continue;
            }
            collect_source_files(&path, base, depth + 1, out)?;
        } else if file_type.is_file() {
            if name.starts_with('.') || DocumentFormat::from_path(&name).is_none() {
                continue;
            }
            if let Ok(relative) = path.strip_prefix(base) {
                out.push(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

/// Files of `path`, sorted. Like documents, it skips hidden directories,
/// `target`, `node_modules` and symbolic links.
fn visit_files(
    path: &Path,
    name: &str,
    depth: usize,
    read: &mut dyn FnMut(&str, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && depth < MAX_DIR_DEPTH {
        let mut entries = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let child = entry.file_name().to_string_lossy().into_owned();
            if !is_skipped(&child) {
                visit_files(&entry.path(), &format!("{name}/{child}"), depth + 1, read)?;
            }
        }
    } else if metadata.is_file() {
        read(name, path)?;
    }
    Ok(())
}

/// Read the code or the reports of a strategy.
fn load_strategy(root: &Path, config: &StrategyConfig) -> Result<Strategy, String> {
    let mut strategy = Strategy::new(config.clone());
    // Paths inside others would only repeat their files.
    let mut paths = config.paths.clone();
    paths.sort();
    paths.dedup();
    let nested = |path: &String| {
        config.paths.iter().any(|other| path.starts_with(&format!("{other}/")))
    };
    let base = root.join(&config.root);
    let absolute = base.canonicalize().unwrap_or_else(|_| base.clone());
    let absolute = absolute.to_string_lossy().replace('\\', "/");
    for path in paths.iter().filter(|path| !nested(path)) {
        // Code must be there; reports appear after a run.
        if config.kind != StrategyKind::Code && !base.join(path).exists() {
            continue;
        }
        visit_files(&base.join(path), path, 0, &mut |name, file| {
            let text = || Ok::<_, std::io::Error>(String::from_utf8_lossy(&fs::read(file)?).into_owned());
            let small = fs::metadata(file)?.len() <= MAX_FILE_BYTES as u64;
            // A path to a file names a report whatever its extension.
            let report = |extension: &str| name == path || name.ends_with(extension);
            match config.kind {
                StrategyKind::Code if small && language_of(name).is_some() => {
                    if file.strip_prefix(&base).is_ok_and(|inside| inside.to_str().is_none()) {
                        return Err(std::io::Error::other(format!("the name {file:?} is not valid UTF-8")));
                    }
                    strategy.code.add_file(name, &text()?);
                }
                StrategyKind::Junit if report(".xml") => strategy.add_junit(name, &text()?),
                StrategyKind::Lcov if report(".info") => strategy.add_lcov(name, &text()?, &absolute),
                _ => {}
            }
            Ok(())
        })
        .map_err(|err| format!("Could not read '{path}': {err}"))?;
    }
    Ok(strategy)
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|a, b| {
        let a_start = a.span.map(|s| s.start).unwrap_or(usize::MAX);
        let b_start = b.span.map(|s| s.start).unwrap_or(usize::MAX);
        (
            a.file.as_str(),
            a_start,
            a.code.as_str(),
            a.node.as_deref().unwrap_or(""),
            a.message.as_str(),
        )
            .cmp(&(
                b.file.as_str(),
                b_start,
                b.code.as_str(),
                b.node.as_deref().unwrap_or(""),
                b.message.as_str(),
            ))
    });
}

struct ScannedFile {
    path: String,
    bytes: String,
    imports: Vec<Import>,
    root: Node,
    extra_roots: Vec<Node>,
}

impl ScannedFile {
    fn new(path: String, bytes: String, parsed: ParsedFile) -> Self {
        Self {
            path,
            bytes,
            imports: parsed.imports,
            root: parsed.root,
            extra_roots: parsed.extra_roots,
        }
    }

    fn roots(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.root).chain(self.extra_roots.iter())
    }

    fn roots_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        std::iter::once(&mut self.root).chain(self.extra_roots.iter_mut())
    }
}

fn read_config(root: &Path, diagnostics: &mut Vec<Diagnostic>) -> Option<String> {
    let path = root.join(CONFIG_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(err) => {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                "E-PROFILE-MISSING"
            } else {
                "E-IO"
            };
            diagnostics.push(Diagnostic::error(
                code,
                format!("Could not read {CONFIG_FILE}: {err}"),
                CONFIG_FILE,
            ));
            None
        }
    }
}

/// What a project is built from.
struct ProjectSources {
    config: Option<String>,
    /// Definitions and documents, by path.
    files: Vec<(String, Vec<u8>)>,
    pending: BTreeMap<String, Option<String>>,
    /// What `_test` can point to, if it was already read.
    tests: Option<Strategies>,
}

/// Load the project profile (`documentall.toml`, definition files and the
/// embedded standard library). Documents are scanned and validated as well so
/// parse, import and classification errors surface consistently.
pub fn load_profile(root: &Path) -> Result<Profile, Vec<Diagnostic>> {
    load_project(root).map(|project| project.profile)
}

/// Load the profile and every Documentall source file under `root`.
pub fn load_project(root: &Path) -> Result<LoadedProject, Vec<Diagnostic>> {
    load_project_as(root, &mut |_, bytes| bytes)
}

/// Load the project as if each of its files had what `read` makes of it.
pub fn load_project_as(
    root: &Path,
    read: &mut dyn FnMut(&str, Vec<u8>) -> Vec<u8>,
) -> Result<LoadedProject, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();

    let config = read_config(root, &mut diagnostics);

    let mut relative_paths = Vec::new();
    if let Err(err) = collect_source_files(root, root, 0, &mut relative_paths) {
        diagnostics.push(Diagnostic::error(
            "E-IO",
            format!("Could not traverse project: {err}"),
            "",
        ));
    }
    let mut doc_paths: Vec<(String, PathBuf)> = Vec::new();
    for path in relative_paths {
        match portable(&path) {
            Some(name) => doc_paths.push((name, path)),
            // Written in any other way it could be the name of another file.
            None => diagnostics.push(Diagnostic::error(
                E_FILE_NAME,
                format!("The name of the file {path:?} is not valid UTF-8: rename it"),
                relative_display(&path),
            )),
        }
    }
    doc_paths.sort_by(|a, b| a.0.cmp(&b.0));

    let mut files = Vec::new();
    for (relative, path) in doc_paths {
        let full_path = root.join(&path);
        if let Ok(metadata) = fs::metadata(&full_path) {
            if metadata.len() > MAX_FILE_BYTES as u64 {
                diagnostics.push(
                    Diagnostic::error(
                        "E-FILE-TOO-LARGE",
                        format!(
                            "File {relative} exceeds the maximum allowed size of {MAX_FILE_BYTES} bytes"
                        ),
                        relative,
                    )
                    .at_span(Span::new(0, 0))
                    .at_line_col(1, 1),
                );
                continue;
            }
        }
        match fs::read(&full_path) {
            Ok(bytes) => {
                let bytes = read(&relative, bytes);
                files.push((relative, bytes));
            }
            Err(err) => diagnostics.push(Diagnostic::error(
                "E-IO",
                format!("Could not read {relative}: {err}"),
                relative,
            )),
        }
    }
    build_project(root, ProjectSources { config, files, pending: BTreeMap::new(), tests: None }, diagnostics)
}

/// Build the project from its files; `diagnostics` are those of reading them.
fn build_project(
    root: &Path,
    project_sources: ProjectSources,
    mut diagnostics: Vec<Diagnostic>,
) -> Result<LoadedProject, Vec<Diagnostic>> {
    let ProjectSources { config, files, pending, tests } = project_sources;
    let config_pair = config.and_then(|text| match parse_config(CONFIG_FILE, &text) {
        Ok(config) => Some((config, text)),
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            None
        }
    });

    let mut scanned: Vec<ScannedFile> = Vec::new();
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    for (relative, raw_bytes) in files {
        let Some(format) = DocumentFormat::from_path(&relative) else {
            diagnostics.push(Diagnostic::error("E-FILE-NAME", "Unknown document source format", relative));
            continue;
        };
        match format.parse(&relative, &raw_bytes) {
            Ok(parsed) => {
                let bytes = String::from_utf8_lossy(&raw_bytes).into_owned();
                sources.insert(relative.clone(), bytes.clone());
                scanned.push(ScannedFile::new(relative, bytes, parsed));
            }
            Err(mut parse_errors) => {
                let text = String::from_utf8_lossy(&raw_bytes).into_owned();
                if format == DocumentFormat::Dall && starts_with_profile_kind(&text) {
                    for error in &mut parse_errors {
                        if error.code == "E-SYNTAX" {
                            error.code = "E-PROFILE-PARSE".to_string();
                        }
                    }
                }
                diagnostics.append(&mut parse_errors);
            }
        }
    }

    // Classification: profile definitions vs documents. A profile file may
    // contain several top-level `_type` declarations, but a file
    // cannot mix profile definitions and document roots.
    let mut definition_files: Vec<DefinitionFile> = Vec::new();
    let mut document_files: Vec<ScannedFile> = Vec::new();
    for file in scanned {
        let roots: Vec<&Node> = file.roots().collect();
        let profile_count = roots
            .iter()
            .filter(|root| {
                root.kind == PROFILE_KIND_TYPE
            })
            .count();
        if profile_count > 0 && profile_count != roots.len() {
            let bad = roots
                .iter()
                .find(|root| {
                    root.kind != PROFILE_KIND_TYPE
                })
                .expect("mixed file has a non-profile root");
            let span = bad.header_span;
            let (line, column) = crate::domain::model::line_col(&file.bytes, span.start);
            diagnostics.push(
                Diagnostic::error(
                    "E-PROFILE-INVALID",
                    "A .dall file cannot mix profile definitions (_type) with document roots",
                    file.path.clone(),
                )
                .at_span(span)
                .at_line_col(line, column)
                .on_node(bad.id.clone()),
            );
            continue;
        }
        if profile_count == roots.len() {
            definition_files.push(DefinitionFile {
                path: file.path.clone(),
                source: file.bytes.clone(),
                parsed: ParsedFile {
                    imports: file.imports.clone(),
                    root: file.root.clone(),
                    extra_roots: file.extra_roots.clone(),
                },
                dialect: USER_DIALECT,
            });
        } else {
            document_files.push(file);
        }
    }

    let config = config_pair.as_ref().map(|(config, _)| config);
    let (registry, profile) = read_types(config, &definition_files, sources, &mut diagnostics);
    let (Some((config, config_bytes)), Some(profile)) = (config_pair, profile) else {
        sort_diagnostics(&mut diagnostics);
        return Err(diagnostics);
    };

    let tests = tests.unwrap_or_else(|| {
        let mut tests = Strategies::new();
        for (name, strategy) in &config.tests {
            match load_strategy(root, strategy) {
                Ok(strategy) => drop(tests.insert(name.clone(), strategy)),
                Err(message) => diagnostics.push(Diagnostic::error(
                    "E-IO",
                    format!("[tests.{name}]: {message}"),
                    CONFIG_FILE,
                )),
            }
        }
        tests
    });

    let mut files: Vec<LoadedFile> = document_files
        .into_iter()
        .map(|file| resolve_document(file, &registry, &mut diagnostics))
        .collect();

    if !diagnostics.is_empty() {
        sort_diagnostics(&mut diagnostics);
        return Err(diagnostics);
    }

    let mut profile_files: Vec<LoadedFile> = Vec::new();
    for file in definition_files {
        profile_files.push(LoadedFile {
            path: file.path.clone(),
            bytes: file.source.clone(),
            imports: file.parsed.imports.clone(),
            root: file.parsed.root.clone(),
            extra_roots: file.parsed.extra_roots.clone(),
        });
    }
    profile_files.sort_by(|a, b| a.path.cmp(&b.path));
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let forest =
        crate::domain::containment::resolve(files.iter().flat_map(LoadedFile::roots)).map_err(|mut errors| {
            for error in &mut errors {
                if let (Some(file), Some(span)) = (files.iter().find(|file| file.path == error.file), error.span) {
                    let (line, column) = crate::domain::model::line_col(&file.bytes, span.start);
                    error.line = Some(line);
                    error.column = Some(column);
                }
            }
            errors
        })?;
    let mut project = LoadedProject {
        forest,
        root_dir: root.to_path_buf(),
        profile,
        config,
        config_path: CONFIG_FILE.to_string(),
        config_bytes,
        profile_files,
        files,
        tests,
        registry,
        file_digests: BTreeMap::new(),
        pending,
        exported: None,
    };
    project.read_evidence();
    Ok(project)
}

/// Types of the standard library and of these files, and the names that files
/// can use. There is no profile if the types make no sense together, or without
/// a configuration.
fn read_types(
    config: Option<&ProjectConfig>,
    definition_files: &[DefinitionFile],
    mut sources: BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) -> (Registry, Option<Profile>) {
    let mut raw_types = load_stdlib_definitions().unwrap_or_else(|mut errors| {
        diagnostics.append(&mut errors);
        Vec::new()
    });
    sources.extend(stdlib_sources());
    for file in definition_files {
        match parse_definition_file(file) {
            Ok(mut types) => raw_types.append(&mut types),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }
    let registry = build_registry(&raw_types);

    // File-local imports.
    let mut imports_by_file: BTreeMap<String, FileImports> = BTreeMap::new();
    for file in definition_files {
        match build_file_imports(&file.path, &file.source, &file.parsed.imports, &registry, file.dialect) {
            Ok(table) => drop(imports_by_file.insert(file.path.clone(), table)),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }
    let profile = config.and_then(|config| {
        assemble_profile(config.clone(), raw_types, &imports_by_file, &sources, &registry)
            .map_err(|mut errors| diagnostics.append(&mut errors))
            .ok()
    });
    (registry, profile)
}

/// The types that a project would have with these definition files, by path.
pub fn types_of(config: &ProjectConfig, texts: BTreeMap<String, String>) -> Result<(Profile, Registry), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut files = Vec::new();
    for (path, source) in &texts {
        match DocumentFormat::Dall.parse(path, source.as_bytes()) {
            Ok(parsed) => files.push(DefinitionFile {
                path: path.clone(),
                source: source.clone(),
                parsed,
                dialect: USER_DIALECT,
            }),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }
    let (registry, profile) = read_types(Some(config), &files, texts, &mut diagnostics);
    match profile {
        Some(profile) if diagnostics.is_empty() => Ok((profile, registry)),
        _ => {
            sort_diagnostics(&mut diagnostics);
            Err(diagnostics)
        }
    }
}

/// Resolve the kinds of a document and validate its file-local imports.
fn resolve_document(
    mut file: ScannedFile,
    registry: &Registry,
    diagnostics: &mut Vec<Diagnostic>,
) -> LoadedFile {
    let table = build_file_imports(&file.path, &file.bytes, &file.imports, registry, USER_DIALECT)
        .unwrap_or_else(|mut errors| {
            diagnostics.append(&mut errors);
            FileImports::default()
        });
    let (path, source) = (file.path.clone(), file.bytes.clone());
    let lines = LineIndex::new(&source);
    for root in file.roots_mut() {
        resolve_document_node(root, &table, registry, &path, &lines, diagnostics);
    }
    LoadedFile {
        path: file.path,
        bytes: file.bytes,
        imports: file.imports,
        root: file.root,
        extra_roots: file.extra_roots,
    }
}

fn stdlib_sources() -> Vec<(String, String)> {
    crate::domain::profile::stdlib_definition_files()
        .into_iter()
        .map(|file| (file.path, file.source))
        .collect()
}

fn resolve_document_node(
    node: &mut Node,
    imports: &FileImports,
    registry: &Registry,
    path: &str,
    lines: &LineIndex<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if node.is_child_link() { return; }
    let span = node.header_span;
    if matches!(
        node.kind.as_str(),
        PROFILE_KIND_TYPE | PROFILE_KIND_FIELD | PROFILE_KIND_CHECK
    ) {
        let (line, column) = lines.line_col(span.start);
        diagnostics.push(
            Diagnostic::error(
                "E-RESERVED-NAME",
                format!(
                    "Reserved node kind '{}' is not allowed inside a document",
                    node.kind
                ),
                path,
            )
            .at_span(span)
            .at_line_col(line, column)
            .on_node(node.id.clone()),
        );
    } else {
        match resolve_type_name(&node.kind, imports, registry, true) {
            Ok(canonical) => node.kind = canonical,
            Err(ResolveError::ImportRequired) => {
                let (line, column) = lines.line_col(span.start);
                diagnostics.push(
                    Diagnostic::error(
                        "E-IMPORT-REQUIRED",
                        format!(
                            "Type '{}' belongs to the standard library and requires a 'use' import in {path}",
                            node.kind
                        ),
                        path,
                    )
                    .at_span(span)
                    .at_line_col(line, column)
                    .on_node(node.id.clone()),
                );
            }
            Err(ResolveError::Unknown) | Err(ResolveError::LocalOutside { .. }) => {
                // Unknown kinds stay unresolved and are reported by validation
                // as E-TYPE-UNKNOWN.
            }
        }
    }

    for child in &mut node.children {
        resolve_document_node(child, imports, registry, path, lines, diagnostics);
    }
}

/// The file that an asset field names, from the root and without `.` or `..`:
/// the same for everyone that checks, copies or serves it.
pub fn asset_path(raw: &str) -> Option<String> {
    if raw.contains('\\') {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    for component in Path::new(raw).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) => names.push(name.to_str()?),
            Component::ParentDir => drop(names.pop()?),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!names.is_empty()).then(|| names.join("/"))
}

/// Deterministic project revision over a path-ordered manifest of files:
/// for each file, `path` + NUL + exact bytes + NUL. The manifest covers
/// `documentall.toml`, every profile definition file and every document; and,
/// with `[tests]`, the ID and digest of every test.
pub fn project_revision(project: &LoadedProject) -> String {
    let mut manifest: Vec<(&str, &str)> = Vec::new();
    manifest.push((project.config_path.as_str(), project.config_bytes.as_str()));
    for file in &project.files {
        manifest.push((file.path.as_str(), file.bytes.as_str()));
    }
    for file in &project.profile_files {
        manifest.push((file.path.as_str(), file.bytes.as_str()));
    }
    manifest.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Sha256::new();
    for (path, bytes) in manifest {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        hasher.update(bytes.as_bytes());
        hasher.update(b"\0");
    }
    // Tests without a document are findings too, so all of them count.
    for (name, strategy) in &project.tests {
        for (id, case) in &strategy.code.cases {
            hasher.update(format!("test:{name}:{id}\0{}\0", case.digest));
        }
        for (path, reason) in &strategy.broken {
            hasher.update(format!("broken:{name}:{path}\0{reason}\0"));
        }
    }
    for node in project.all_nodes() {
        for found in project.evidence(node) {
            // Code is above; running a program does not change the project.
            if matches!(found.kind, StrategyKind::Code | StrategyKind::Command) {
                continue;
            }
            let digest = found.digest.as_deref().unwrap_or_default();
            hasher.update(format!("evidence:{}:{}\0", found.strategy, found.target));
            hasher.update(format!("{digest}\0{}\0{}\0", found.status.label(), found.detail));
        }
    }
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

/// Resolve and canonicalize the project root, preserving the CLI-facing
/// error messages for missing directories and canonicalization failures.
pub fn resolve_root(root: &Path) -> Result<PathBuf, String> {
    if !root.is_dir() {
        return Err(format!(
            "Root '{}' does not exist or is not a directory",
            root.display()
        ));
    }
    root.canonicalize()
        .map_err(|err| format!("Could not resolve root '{}': {err}", root.display()))
}

/// Resolve `paths` given to `check` into canonical project-relative scopes.
pub fn resolve_check_scopes(root: &Path, paths: &[String]) -> Result<Vec<String>, String> {
    let mut scopes = Vec::new();
    for raw in paths {
        let requested = Path::new(raw);
        if raw.is_empty()
            || requested.is_absolute()
            || requested.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(format!("invalid path or outside root: {raw}"));
        }
        let joined = root.join(requested);
        if !joined.exists() {
            return Err(format!("Path '{raw}' does not exist"));
        }
        let canonical = joined
            .canonicalize()
            .map_err(|err| format!("Could not resolve path '{raw}': {err}"))?;
        if !canonical.starts_with(root) {
            return Err(format!("Path '{raw}' is outside the project root"));
        }
        let relative = canonical.strip_prefix(root).unwrap_or(Path::new(""));
        let mut parts = Vec::new();
        for component in relative.components() {
            if let Component::Normal(part) = component {
                let Some(part) = part.to_str() else {
                    return Err(format!("Path '{raw}' leads to a name that is not valid UTF-8"));
                };
                parts.push(part.to_string());
            }
        }
        scopes.push(parts.join("/"));
    }
    Ok(scopes)
}
