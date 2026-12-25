//! Workspace adapter: project loading, `*.dall` traversal, path confinement
//! and the deterministic project revision manifest.
//!
//! This is the concrete filesystem boundary for reading a documentall project.
//! Operations and the application layer receive the resulting [`LoadedProject`]
//! instead of walking the filesystem themselves.
//!
//! v2 has no reserved profile directory: every `.dall` file under the root is
//! scanned and classified by its root kind (`_type` is a profile
//! definitions, anything else is a document). Project configuration lives in
//! `documentall.toml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::adapters::fs_store::FileChange;
use crate::domain::evidence::{parse_link, Evidence, Strategies, Strategy, StrategyConfig, StrategyKind};
use crate::domain::identity::RESERVED_TEST;
use crate::domain::model::{Diagnostic, Import, Node, ParsedFile, Span, Value};
use crate::domain::profile::{
    assemble_profile, build_file_imports, build_registry, load_stdlib_definitions, parse_config,
    parse_definition_file, resolve_type_name, DefinitionFile, FileImports, Profile,
    ProjectConfig, Registry, ResolveError, CONFIG_FILE, USER_DIALECT,
};
use crate::domain::syntax::{
    parse_file_bytes, starts_with_profile_kind, MAX_FILE_BYTES, PROFILE_KIND_CHECK,
    PROFILE_KIND_FIELD, PROFILE_KIND_TYPE,
};
use crate::domain::testcode::language_of;

const MAX_DIR_DEPTH: usize = 64;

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
    /// What `_test` can point to, by strategy.
    pub tests: Strategies,
    /// Names that documents can use, to read edited documents by the same rules.
    #[serde(skip)]
    pub registry: Registry,
    /// Digests of the files that documents give as evidence, by strategy and
    /// target. They are read once, so every result of an operation agrees.
    #[serde(skip)]
    pub file_digests: BTreeMap<(String, String), Option<String>>,
}

impl LoadedProject {
    /// The project that `load_project` would read once `changes` to its
    /// documents are written: their exact bytes go through the same rules.
    pub fn with_changes(&self, changes: &[FileChange]) -> Result<Self, Vec<Diagnostic>> {
        let mut project = self.clone();
        let mut diagnostics = Vec::new();
        for change in changes {
            project.files.retain(|file| file.path != change.path);
            let Some(text) = &change.after else {
                continue;
            };
            match parse_file_bytes(&change.path, text.as_bytes()) {
                Ok(parsed) => {
                    let scanned = ScannedFile::new(change.path.clone(), text.clone(), parsed);
                    let file = resolve_document(scanned, &self.registry, &mut diagnostics);
                    project.files.push(file);
                }
                Err(mut errors) => diagnostics.append(&mut errors),
            }
        }
        if !diagnostics.is_empty() {
            sort_diagnostics(&mut diagnostics);
            return Err(diagnostics);
        }
        project.files.sort_by(|a, b| a.path.cmp(&b.path));
        project.read_evidence();
        Ok(project)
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
                        .or_insert_with(|| file_digest(&self.root_dir.join(&strategy.config.root), target));
                }
            }
        }
        self.file_digests = digests;
    }

    /// What every well-formed `_test` of a node points to.
    pub fn evidence(&self, node: &Node) -> Vec<Evidence> {
        self.links(node)
            .map(|(strategy, name, target)| {
                strategy.evidence(name, target, |path| {
                    self.file_digests.get(&(name.to_string(), path.to_string())).cloned().flatten()
                })
            })
            .collect()
    }

    pub fn all_nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        for file in &self.files {
            for root in file.roots() {
                root.walk(&mut out);
            }
        }
        out
    }

    pub fn find_node(&self, id: &str) -> Option<&Node> {
        for file in &self.files {
            for root in file.roots() {
                if let Some(node) = root.find(id) {
                    return Some(node);
                }
            }
        }
        None
    }

    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        for file in &self.files {
            for root in file.roots() {
                if let Some(parent) = root.parent_of(id) {
                    return Some(parent);
                }
            }
        }
        None
    }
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
    if !names.last().is_some_and(|name| name.ends_with(".dall")) {
        return Some("document files must end with '.dall'".to_string());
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

fn collect_dall_files(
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
            collect_dall_files(&path, base, depth + 1, out)?;
        } else if file_type.is_file() {
            if name.starts_with('.') || !name.ends_with(".dall") {
                continue;
            }
            if let Ok(relative) = path.strip_prefix(base) {
                out.push(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

/// Digest of a file inside `base`, without following links out of it.
fn file_digest(base: &Path, path: &str) -> Option<String> {
    let base = base.canonicalize().ok()?;
    let file = base.join(path).canonicalize().ok()?;
    if !file.starts_with(&base) || !file.is_file() {
        return None;
    }
    Some(hex::encode(&Sha256::digest(fs::read(file).ok()?)[..16]))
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

fn read_config(root: &Path, diagnostics: &mut Vec<Diagnostic>) -> Option<(ProjectConfig, String)> {
    let path = root.join(CONFIG_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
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
            return None;
        }
    };
    match parse_config(CONFIG_FILE, &text) {
        Ok(config) => Some((config, text)),
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            None
        }
    }
}

/// Load the project profile (`documentall.toml`, definition files and the
/// embedded standard library). Documents are scanned and validated as well so
/// parse, import and classification errors surface consistently.
pub fn load_profile(root: &Path) -> Result<Profile, Vec<Diagnostic>> {
    load_bundle(root).map(|project| project.profile)
}

/// Load the profile and every `*.dall` file under `root`.
pub fn load_project(root: &Path) -> Result<LoadedProject, Vec<Diagnostic>> {
    load_bundle(root)
}

fn load_bundle(root: &Path) -> Result<LoadedProject, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();

    let config_pair = read_config(root, &mut diagnostics);

    let mut relative_paths = Vec::new();
    if let Err(err) = collect_dall_files(root, root, 0, &mut relative_paths) {
        diagnostics.push(Diagnostic::error(
            "E-IO",
            format!("Could not traverse project: {err}"),
            "",
        ));
    }
    let mut doc_paths: Vec<(String, PathBuf)> = relative_paths
        .into_iter()
        .map(|rel| (relative_display(&rel), rel))
        .collect();
    doc_paths.sort_by(|a, b| a.0.cmp(&b.0));

    let mut scanned: Vec<ScannedFile> = Vec::new();
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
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
        let raw_bytes = match fs::read(&full_path) {
            Ok(bytes) => bytes,
            Err(err) => {
                diagnostics.push(Diagnostic::error(
                    "E-IO",
                    format!("Could not read {relative}: {err}"),
                    relative,
                ));
                continue;
            }
        };
        match parse_file_bytes(&relative, &raw_bytes) {
            Ok(parsed) => {
                let bytes = String::from_utf8_lossy(&raw_bytes).into_owned();
                sources.insert(relative.clone(), bytes.clone());
                scanned.push(ScannedFile::new(relative, bytes, parsed));
            }
            Err(mut parse_errors) => {
                let text = String::from_utf8_lossy(&raw_bytes).into_owned();
                if starts_with_profile_kind(&text) {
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

    // Standard library declarations (embedded).
    let std_types = match load_stdlib_definitions() {
        Ok(value) => value,
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            Vec::new()
        }
    };
    for (path, source) in stdlib_sources() {
        sources.insert(path, source);
    }

    let mut raw_types = std_types;
    for file in &definition_files {
        match parse_definition_file(file) {
            Ok(mut types) => raw_types.append(&mut types),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    let registry = build_registry(&raw_types);

    // File-local imports.
    let mut imports_by_file: BTreeMap<String, FileImports> = BTreeMap::new();
    for file in &definition_files {
        match build_file_imports(
            &file.path,
            &file.source,
            &file.parsed.imports,
            &registry,
            file.dialect,
        ) {
            Ok(table) => {
                imports_by_file.insert(file.path.clone(), table);
            }
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    let Some((config, config_bytes)) = config_pair else {
        sort_diagnostics(&mut diagnostics);
        return Err(diagnostics);
    };

    let profile = match assemble_profile(
        config.clone(),
        raw_types,
        &imports_by_file,
        &sources,
        &registry,
    ) {
        Ok(profile) => profile,
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            sort_diagnostics(&mut diagnostics);
            return Err(diagnostics);
        }
    };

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

    let mut project = LoadedProject {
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
    };
    project.read_evidence();
    Ok(project)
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
    for root in file.roots_mut() {
        resolve_document_node(root, &table, registry, &path, &source, &mut Vec::new(), diagnostics);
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
    source: &str,
    ancestors: &mut Vec<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let span = node.header_span;
    if matches!(
        node.kind.as_str(),
        PROFILE_KIND_TYPE | PROFILE_KIND_FIELD | PROFILE_KIND_CHECK
    ) {
        let (line, column) = crate::domain::model::line_col(source, span.start);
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
            Ok(canonical) => {
                if let Some(owner) = registry.local_owners.get(&canonical) {
                    let allowed = ancestors.iter().any(|kind| kind == owner);
                    if !allowed {
                        let (line, column) = crate::domain::model::line_col(source, span.start);
                        diagnostics.push(
                            Diagnostic::error(
                                "E-LOCAL-TYPE-OUTSIDE",
                                format!(
                                    "Local type '{canonical}' is private to '{owner}' and can only appear inside an instance of '{owner}'"
                                ),
                                path,
                            )
                            .at_span(span)
                            .at_line_col(line, column)
                            .on_node(node.id.clone()),
                        );
                    }
                }
                node.kind = canonical;
            }
            Err(ResolveError::ImportRequired) => {
                let (line, column) = crate::domain::model::line_col(source, span.start);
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

    ancestors.push(node.kind.clone());
    for child in &mut node.children {
        resolve_document_node(
            child,
            imports,
            registry,
            path,
            source,
            ancestors,
            diagnostics,
        );
    }
    ancestors.pop();
}

fn normalized_relative(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('\\') || raw.contains('\\') {
        return None;
    }
    let mut normalized = PathBuf::new();
    let mut depth = 0usize;
    for component in Path::new(raw).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                normalized.push(part);
                depth += 1;
            }
            Component::ParentDir => {
                if depth == 0 {
                    return None;
                }
                normalized.pop();
                depth -= 1;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if normalized.as_os_str().is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// Resolve a project-relative path safely under `root`, rejecting absolute
/// paths, `..` escapes and symlinks that resolve outside the project root.
pub fn resolve_under_root(root: &Path, raw: &str) -> Option<PathBuf> {
    let relative = normalized_relative(raw)?;
    let path = root.join(&relative);
    if !path.is_file() {
        return None;
    }
    let root_canon = root.canonicalize().ok()?;
    let path_canon = path.canonicalize().ok()?;
    if !path_canon.starts_with(&root_canon) {
        return None;
    }
    Some(path_canon)
}

pub fn asset_exists_under_root(root: &Path, raw: &str) -> bool {
    resolve_under_root(root, raw).is_some()
}

/// Read a project-relative file only when it resolves inside the project root.
pub fn read_under_root(root: &Path, raw: &str) -> Option<Vec<u8>> {
    let path = resolve_under_root(root, raw)?;
    fs::read(path).ok()
}

/// Size in bytes of a project-relative file confined to the project root.
pub fn file_size_under_root(root: &Path, raw: &str) -> Option<u64> {
    let path = resolve_under_root(root, raw)?;
    fs::metadata(path).ok().map(|metadata| metadata.len())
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
                parts.push(part.to_string_lossy().into_owned());
            }
        }
        scopes.push(parts.join("/"));
    }
    Ok(scopes)
}
