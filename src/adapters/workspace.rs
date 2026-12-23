//! Workspace adapter: project loading, `*.dall` traversal, path confinement
//! and the deterministic project revision manifest.
//!
//! This is the concrete filesystem boundary for reading a documentall project.
//! Operations and the application layer receive the resulting [`LoadedProject`]
//! instead of walking the filesystem themselves.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::domain::model::{Diagnostic, Node, Span};
use crate::domain::profile::{parse_profile_str, Profile, PROFILE_FILE};
use crate::domain::syntax::{parse_bytes, MAX_FILE_BYTES};

const MAX_DIR_DEPTH: usize = 64;

#[derive(Clone, Debug, Serialize)]
pub struct LoadedFile {
    pub path: String,
    pub bytes: String,
    pub root: Node,
}

#[derive(Clone, Debug, Serialize)]
pub struct LoadedProject {
    pub root_dir: PathBuf,
    pub profile: Profile,
    pub files: Vec<LoadedFile>,
}

impl LoadedProject {
    pub fn all_nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        for file in &self.files {
            file.root.walk(&mut out);
        }
        out
    }

    pub fn find_node(&self, id: &str) -> Option<&Node> {
        for file in &self.files {
            if let Some(node) = file.root.find(id) {
                return Some(node);
            }
        }
        None
    }

    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        for file in &self.files {
            if let Some(parent) = file.root.parent_of(id) {
                return Some(parent);
            }
        }
        None
    }
}

/// Load `<root>/documentall.toml`. Calls `merge_std` when `use_std = true`.
pub fn load_profile(root: &Path) -> Result<Profile, Vec<Diagnostic>> {
    let path = root.join(PROFILE_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            return Err(vec![Diagnostic::error(
                "E-PROFILE-MISSING",
                format!("Could not read {PROFILE_FILE}: {err}"),
                PROFILE_FILE,
            )]);
        }
    };
    parse_profile_str(&text)
}

fn relative_display(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn collect_doc_files(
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
            if name.starts_with('.') || matches!(name.as_str(), "target" | "node_modules") {
                continue;
            }
            collect_doc_files(&path, base, depth + 1, out)?;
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

/// Load the profile and every `*.dall` file under `root`.
///
/// Profile and parse diagnostics are accumulated before returning an error.
pub fn load_project(root: &Path, _as_of: Option<&str>) -> Result<LoadedProject, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();

    let profile = match load_profile(root) {
        Ok(profile) => Some(profile),
        Err(mut errors) => {
            diagnostics.append(&mut errors);
            None
        }
    };

    let mut relative_paths = Vec::new();
    if let Err(err) = collect_doc_files(root, root, 0, &mut relative_paths) {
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
        match parse_bytes(&relative, &raw_bytes) {
            Ok(root_node) => {
                let bytes = String::from_utf8_lossy(&raw_bytes).into_owned();
                files.push(LoadedFile {
                    path: relative,
                    bytes,
                    root: root_node,
                });
            }
            Err(mut parse_errors) => diagnostics.append(&mut parse_errors),
        }
    }

    if !diagnostics.is_empty() {
        sort_diagnostics(&mut diagnostics);
        return Err(diagnostics);
    }

    let Some(profile) = profile else {
        return Err(vec![Diagnostic::error(
            "E-PROFILE-MISSING",
            "Profile unavailable",
            PROFILE_FILE,
        )]);
    };

    Ok(LoadedProject {
        root_dir: root.to_path_buf(),
        profile,
        files,
    })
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

/// Deterministic project revision over a path-ordered manifest of files:
/// for each file, `path` + NUL + exact bytes + NUL.
pub fn project_revision(project: &LoadedProject) -> String {
    let mut files: Vec<&LoadedFile> = project.files.iter().collect();
    files.sort_by(|a, b| a.path.as_str().cmp(b.path.as_str()));
    let mut hasher = Sha256::new();
    for file in files {
        hasher.update(file.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(file.bytes.as_bytes());
        hasher.update(b"\0");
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
