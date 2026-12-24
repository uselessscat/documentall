//! Filesystem store adapter: atomic multi-file writes with backups/rollback,
//! permission preservation, safe relative paths and confined `--ops` input.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tempfile::{Builder, NamedTempFile};

use crate::domain::model::Diagnostic;

pub fn safe_relative(path: &str) -> Option<PathBuf> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Whether a project file holds exactly `expected`; `None` means that it does
/// not exist.
pub fn has_content(root: &Path, path: &str, expected: Option<&str>) -> Result<bool, Diagnostic> {
    let Some(relative) = safe_relative(path) else {
        return Err(Diagnostic::error(
            "E-IO",
            format!("Path outside the project root: {path}"),
            path,
        ));
    };
    match fs::read(root.join(relative)) {
        Ok(bytes) => Ok(expected.is_some_and(|text| text.as_bytes() == bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(expected.is_none()),
        Err(err) => Err(Diagnostic::error(
            "E-IO",
            format!("Could not read {path}: {err}"),
            path,
        )),
    }
}

struct PreparedWrite {
    relative: String,
    destination: PathBuf,
    temp: Option<NamedTempFile>,
    backup: PathBuf,
    has_backup: bool,
}

struct PreparedDelete {
    relative: String,
    destination: PathBuf,
    backup: PathBuf,
    has_backup: bool,
}

fn cleanup_prepared(items: &mut [PreparedWrite]) {
    for item in items {
        // Dropping the NamedTempFile removes it if it was never persisted.
        let _ = item.temp.take();
        if item.has_backup {
            let _ = fs::remove_file(&item.backup);
        }
    }
}

fn cleanup_deletes(items: &mut [PreparedDelete]) {
    for item in items {
        if item.has_backup {
            let _ = fs::remove_file(&item.backup);
        }
    }
}

pub fn write_all_atomic(root: &Path, files: &[(String, &str)]) -> Result<(), Diagnostic> {
    apply_atomic_changes(root, files, &[])
}

/// Write and delete files as one atomic batch: every write is fsynced to a
/// temporary file before any destination is touched, originals are backed up,
/// and a failure restores replaced files and re-creates already deleted ones.
pub fn apply_atomic_changes(
    root: &Path,
    files: &[(String, &str)],
    deletes: &[String],
) -> Result<(), Diagnostic> {
    if files.is_empty() && deletes.is_empty() {
        return Ok(());
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let mut prepared: Vec<PreparedWrite> = Vec::new();
    let mut prepared_deletes: Vec<PreparedDelete> = Vec::new();

    // Phase 1: prepare and fsync every temporary file, preserving permissions.
    for (idx, (relative, text)) in files.iter().enumerate() {
        let Some(relative_path) = safe_relative(relative) else {
            cleanup_prepared(&mut prepared);
            return Err(Diagnostic::error(
                "E-IO",
                format!("Path outside the project root: {relative}"),
                relative.as_str(),
            ));
        };
        let destination = root.join(&relative_path);
        let parent = destination.parent().unwrap_or(root);
        if !parent.exists() {
            if let Err(err) = fs::create_dir_all(parent) {
                cleanup_prepared(&mut prepared);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not create parent directory for {relative}: {err}"),
                    relative.as_str(),
                ));
            }
        }
        let file_name = destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let backup = parent.join(format!(".{file_name}.bak.{pid}.{nanos}.{idx}"));
        let permissions = fs::metadata(&destination)
            .ok()
            .map(|metadata| metadata.permissions());

        let create_result = (|| -> std::io::Result<NamedTempFile> {
            let mut temp = Builder::new()
                .prefix(&format!(".{file_name}.tmp."))
                .tempfile_in(parent)?;
            temp.write_all(text.as_bytes())?;
            temp.as_file().sync_all()?;
            if let Some(perms) = &permissions {
                temp.as_file().set_permissions(perms.clone())?;
            }
            Ok(temp)
        })();
        let temp = match create_result {
            Ok(temp) => temp,
            Err(err) => {
                cleanup_prepared(&mut prepared);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not write {relative}: {err}"),
                    relative.as_str(),
                ));
            }
        };
        prepared.push(PreparedWrite {
            relative: relative.clone(),
            destination,
            temp: Some(temp),
            backup,
            has_backup: false,
        });
    }

    for (idx, relative) in deletes.iter().enumerate() {
        let Some(relative_path) = safe_relative(relative) else {
            cleanup_prepared(&mut prepared);
            return Err(Diagnostic::error(
                "E-IO",
                format!("Path outside the project root: {relative}"),
                relative.as_str(),
            ));
        };
        let destination = root.join(&relative_path);
        let parent = destination.parent().unwrap_or(root);
        let file_name = destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let backup_index = files.len() + idx;
        let backup = parent.join(format!(".{file_name}.bak.{pid}.{nanos}.{backup_index}"));
        prepared_deletes.push(PreparedDelete {
            relative: relative.clone(),
            destination,
            backup,
            has_backup: false,
        });
    }

    // Phase 2: back up every original before touching destinations.
    for item in prepared.iter_mut() {
        if item.destination.exists() {
            if let Err(err) = fs::copy(&item.destination, &item.backup) {
                let backup = item.backup.clone();
                let relative = item.relative.clone();
                cleanup_prepared(&mut prepared);
                cleanup_deletes(&mut prepared_deletes);
                let _ = fs::remove_file(&backup);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not back up {relative}: {err}"),
                    relative,
                ));
            }
            item.has_backup = true;
        }
    }
    for item in prepared_deletes.iter_mut() {
        if item.destination.exists() {
            if let Err(err) = fs::copy(&item.destination, &item.backup) {
                let backup = item.backup.clone();
                let relative = item.relative.clone();
                cleanup_prepared(&mut prepared);
                cleanup_deletes(&mut prepared_deletes);
                let _ = fs::remove_file(&backup);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not back up {relative}: {err}"),
                    relative,
                ));
            }
            item.has_backup = true;
        }
    }

    // Phase 3: persist all temporaries atomically; on failure restore
    // already-replaced files and drop/persist-fail temporaries for cleanup.
    let mut renamed: Vec<usize> = Vec::new();
    for idx in 0..prepared.len() {
        let relative = prepared[idx].relative.clone();
        let destination = prepared[idx].destination.clone();
        let temp = prepared[idx]
            .temp
            .take()
            .expect("prepared temporary file present");
        match temp.persist(&destination) {
            Ok(_) => {
                renamed.push(idx);
            }
            Err(err) => {
                // Dropping the persisted file handle removes the still-unpersisted temp.
                drop(err.file);
                for &ridx in renamed.iter().rev() {
                    let item = &prepared[ridx];
                    if item.has_backup {
                        if fs::rename(&item.backup, &item.destination).is_err() {
                            if fs::copy(&item.backup, &item.destination).is_ok() {
                                let _ = fs::remove_file(&item.backup);
                            }
                        }
                    } else {
                        let _ = fs::remove_file(&item.destination);
                    }
                }
                cleanup_prepared(&mut prepared);
                cleanup_deletes(&mut prepared_deletes);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not replace {relative}: {}", err.error),
                    relative,
                ));
            }
        }
    }

    // Phase 4: remove deleted files; on failure restore every deleted file and
    // every already-replaced write so the batch stays all-or-nothing.
    let mut removed: Vec<usize> = Vec::new();
    for idx in 0..prepared_deletes.len() {
        if !prepared_deletes[idx].destination.exists() {
            continue;
        }
        let relative = prepared_deletes[idx].relative.clone();
        let destination = prepared_deletes[idx].destination.clone();
        match fs::remove_file(&destination) {
            Ok(()) => removed.push(idx),
            Err(err) => {
                for &didx in removed.iter().rev() {
                    let item = &prepared_deletes[didx];
                    if item.has_backup {
                        let _ = fs::copy(&item.backup, &item.destination);
                    }
                }
                for &ridx in renamed.iter().rev() {
                    let item = &prepared[ridx];
                    if item.has_backup {
                        if fs::rename(&item.backup, &item.destination).is_err() {
                            if fs::copy(&item.backup, &item.destination).is_ok() {
                                let _ = fs::remove_file(&item.backup);
                            }
                        }
                    } else {
                        let _ = fs::remove_file(&item.destination);
                    }
                }
                cleanup_prepared(&mut prepared);
                cleanup_deletes(&mut prepared_deletes);
                return Err(Diagnostic::error(
                    "E-IO",
                    format!("Could not delete {relative}: {err}"),
                    relative,
                ));
            }
        }
    }

    for item in &prepared {
        if item.has_backup {
            let _ = fs::remove_file(&item.backup);
        }
    }
    for item in &prepared_deletes {
        if item.has_backup {
            let _ = fs::remove_file(&item.backup);
        }
    }
    Ok(())
}

/// Write a derived artifact to a user-chosen path (which may be outside the
/// project). Model sources are never a valid destination.
pub fn write_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.ends_with(".dall") || name == "documentall.toml" {
        return Err(format!(
            "Refusing to overwrite a model source with an export: {}",
            path.display()
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|err| format!("Could not write {}: {err}", path.display()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsErrorKind {
    Usage,
    Io,
}

#[derive(Clone, Debug)]
pub struct FsError {
    pub kind: FsErrorKind,
    pub message: String,
}

impl FsError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            kind: FsErrorKind::Usage,
            message: message.into(),
        }
    }

    fn io(message: impl Into<String>) -> Self {
        Self {
            kind: FsErrorKind::Io,
            message: message.into(),
        }
    }
}

/// Resolve the `--ops` path confined to the project root.
pub fn resolve_ops_file(root: &Path, raw: &str) -> Result<PathBuf, FsError> {
    if raw.is_empty() {
        return Err(FsError::usage("empty --ops path"));
    }
    let requested = Path::new(raw);
    if requested
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(FsError::usage(format!(
            "--ops path cannot contain '..': {raw}"
        )));
    }
    let candidate = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested)
    };
    let canonical = candidate
        .canonicalize()
        .map_err(|err| FsError::io(format!("Could not read operations file '{raw}': {err}")))?;
    if !canonical.starts_with(root) {
        return Err(FsError::usage(format!(
            "--ops path is outside the project root: {raw}"
        )));
    }
    if !canonical.is_file() {
        return Err(FsError::io(format!("--ops path is not a file: {raw}")));
    }
    Ok(canonical)
}

/// Read operations JSON from stdin (`-`) or from a confined project file.
pub fn read_ops_text(root: &Path, source: &str) -> Result<String, FsError> {
    if source == "-" {
        let mut buffer = String::new();
        io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|err| FsError::io(format!("Could not read operations from stdin: {err}")))?;
        Ok(buffer)
    } else {
        let path = resolve_ops_file(root, source)?;
        fs::read_to_string(&path)
            .map_err(|err| FsError::io(format!("Could not read operations file '{source}': {err}")))
    }
}
