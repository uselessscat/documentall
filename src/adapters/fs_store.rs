//! Filesystem store adapter: atomic multi-file writes with backups/rollback, one
//! writer at a time, permission preservation, safe relative paths and confined `--ops` input.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use tempfile::{Builder, NamedTempFile};

use crate::domain::model::Diagnostic;
use crate::domain::source::DocumentFormat;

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

/// The project is not the one that a change was computed from.
pub const E_REVISION_CONFLICT: &str = "E-REVISION-CONFLICT";

/// One file of a batch. `None` means the file does not exist on that side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The turn to write a project: whoever writes takes it before reading what the
/// change is computed from, so simultaneous writers queue instead of colliding.
#[derive(Debug)]
pub struct ProjectLock(#[allow(dead_code)] Option<File>);

/// Another `dall` did not finish writing in time.
pub const E_PROJECT_BUSY: &str = "E-PROJECT-BUSY";

/// How long a writer waits for its turn, and how often it looks.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(10);

/// Wait until no other `dall` is writing the project, and keep it so until the
/// result is dropped: what is read meanwhile is still so when it is written.
/// The lock is on the folder itself, because a change is validated with all of
/// the project, and it leaves no file. The system frees it if the program dies.
///
/// Where a folder cannot be locked (Windows, some network drives) there is no
/// lock: files changed by others are still detected by their content.
pub fn lock_project(root: &Path) -> Result<ProjectLock, Diagnostic> {
    lock_within(root, LOCK_WAIT)
}

fn lock_within(root: &Path, limit: Duration) -> Result<ProjectLock, Diagnostic> {
    let Ok(folder) = File::open(root) else {
        return Ok(ProjectLock(None));
    };
    let start = Instant::now();
    loop {
        match folder.try_lock() {
            Ok(()) => return Ok(ProjectLock(Some(folder))),
            Err(TryLockError::Error(_)) => return Ok(ProjectLock(None)),
            Err(TryLockError::WouldBlock) if start.elapsed() < limit => sleep(LOCK_POLL),
            Err(TryLockError::WouldBlock) => {
                let message = format!(
                    "Another dall has been writing this project for more than {} seconds; nothing was written, try again",
                    limit.as_secs()
                );
                return Err(Diagnostic::error(E_PROJECT_BUSY, message, ""));
            }
        }
    }
}

/// What a destination must hold for a step to replace it.
enum Expected<'a> {
    Anything,
    Content(Option<&'a [u8]>),
}

/// One file of an atomic batch, from its temporary file to its destination.
struct Step<'a> {
    path: &'a str,
    destination: PathBuf,
    expected: Expected<'a>,
    after: Option<&'a [u8]>,
    temp: Option<NamedTempFile>,
    /// Copy of what the destination held.
    backup: Option<PathBuf>,
    /// The destination was already replaced or deleted.
    done: bool,
}

impl<'a> Step<'a> {
    fn new(
        root: &Path,
        path: &'a str,
        expected: Expected<'a>,
        after: Option<&'a [u8]>,
    ) -> Result<Self, Diagnostic> {
        let Some(relative) = safe_relative(path) else {
            return Err(Diagnostic::error(
                "E-IO",
                format!("Path outside the project root: {path}"),
                path,
            ));
        };
        Ok(Self::at(path, root.join(relative), expected, after))
    }

    fn at(path: &'a str, destination: PathBuf, expected: Expected<'a>, after: Option<&'a [u8]>) -> Self {
        Self {
            path,
            destination,
            expected,
            after,
            temp: None,
            backup: None,
            done: false,
        }
    }

    fn error(&self, action: &str, err: impl Display) -> Diagnostic {
        Diagnostic::error("E-IO", format!("Could not {action} {}: {err}", self.path), self.path)
    }

    fn conflict(&self) -> Diagnostic {
        Diagnostic::error(
            E_REVISION_CONFLICT,
            format!("{} changed on disk while the change was being prepared", self.path),
            self.path,
        )
    }

    /// A hidden name next to the destination, which project scans skip.
    fn sibling(&self, suffix: &str) -> PathBuf {
        let name = self.destination.file_name().unwrap_or_default().to_string_lossy();
        self.destination.with_file_name(format!(".{name}.{suffix}"))
    }

    /// Write and fsync the new content next to the destination, with the
    /// permissions of the file that it replaces.
    fn stage(&mut self) -> Result<(), Diagnostic> {
        let Some(after) = self.after else {
            return Ok(());
        };
        let parent = self.destination.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(|err| self.error("create the folder of", err))?;
        let write = || -> io::Result<NamedTempFile> {
            let prefix = self.sibling("tmp.");
            let prefix = prefix.file_name().unwrap_or_default();
            let mut builder = Builder::new();
            builder.prefix(prefix);
            // Like any new file, and not only for its owner.
            #[cfg(unix)]
            builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
            let mut temp = builder.tempfile_in(parent)?;
            temp.write_all(after)?;
            temp.as_file().sync_all()?;
            if let Ok(metadata) = fs::metadata(&self.destination) {
                temp.as_file().set_permissions(metadata.permissions())?;
            }
            Ok(temp)
        };
        self.temp = Some(write().map_err(|err| self.error("write", err))?);
        Ok(())
    }

    /// Copy the destination, and check on that copy that it is as expected.
    fn back_up(&mut self, batch: &str) -> Result<(), Diagnostic> {
        let exists = fs::symlink_metadata(&self.destination).is_ok();
        match self.expected {
            Expected::Content(expected) if expected.is_some() != exists => {
                return Err(self.conflict());
            }
            _ if !exists => return Ok(()),
            _ => {}
        }
        let backup = self.sibling(&format!("bak.{batch}"));
        self.backup = Some(backup.clone());
        fs::copy(&self.destination, &backup).map_err(|err| self.error("back up", err))?;
        if let Expected::Content(Some(expected)) = self.expected {
            let found = fs::read(&backup).map_err(|err| self.error("back up", err))?;
            if found != expected {
                return Err(self.conflict());
            }
        }
        Ok(())
    }

    fn publish(&mut self) -> Result<(), Diagnostic> {
        match self.temp.take() {
            // Nothing was there: whatever appeared since is not overwritten.
            Some(temp) if self.backup.is_none() => {
                temp.persist_noclobber(&self.destination).map_err(|err| {
                    if err.error.kind() == io::ErrorKind::AlreadyExists {
                        self.conflict()
                    } else {
                        self.error("replace", err.error)
                    }
                })?;
            }
            Some(temp) => {
                temp.persist(&self.destination)
                    .map_err(|err| self.error("replace", err.error))?;
            }
            None if self.backup.is_some() => {
                fs::remove_file(&self.destination).map_err(|err| self.error("delete", err))?;
            }
            None => return Ok(()),
        }
        self.done = true;
        Ok(())
    }

    /// Leave the destination as it was.
    fn undo(&self) -> io::Result<()> {
        if !self.done {
            return Ok(());
        }
        match &self.backup {
            Some(backup) => fs::rename(backup, &self.destination)
                .or_else(|_| fs::copy(backup, &self.destination).map(drop)),
            None => fs::remove_file(&self.destination),
        }
    }

    fn discard_backup(&self) {
        if let Some(backup) = &self.backup {
            let _ = fs::remove_file(backup);
        }
    }
}

/// Undo a batch that failed. What cannot be restored keeps its backup, and the
/// error says where it is.
fn roll_back(steps: &[Step], mut failure: Diagnostic) -> Diagnostic {
    for step in steps.iter().rev() {
        match (step.undo(), &step.backup) {
            (Ok(()), _) => step.discard_backup(),
            (Err(err), Some(backup)) => failure.message.push_str(&format!(
                "; {} could not be restored either ({err}): its previous content is in {}",
                step.path,
                backup.display()
            )),
            (Err(err), None) => failure.message.push_str(&format!(
                "; {}, which is new, could not be removed ({err})",
                step.path
            )),
        }
    }
    failure
}

/// Write and delete files as one batch: every write is fsynced to a temporary
/// file and every original is backed up before any destination is touched, and
/// a failure restores them all.
fn commit(mut steps: Vec<Step>) -> Result<(), Diagnostic> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let batch = format!("{}.{nanos}", std::process::id());
    let result = steps
        .iter_mut()
        .try_for_each(Step::stage)
        .and_then(|()| steps.iter_mut().try_for_each(|step| step.back_up(&batch)))
        .and_then(|()| steps.iter_mut().try_for_each(Step::publish));
    match result {
        Ok(()) => {
            steps.iter().for_each(Step::discard_backup);
            Ok(())
        }
        Err(failure) => Err(roll_back(&steps, failure)),
    }
}

/// Write a batch of project files, unless one of them no longer holds what the
/// batch was computed from.
pub fn apply_changes(root: &Path, changes: &[FileChange]) -> Result<(), Diagnostic> {
    let steps = changes
        .iter()
        .map(|change| {
            let expected = Expected::Content(change.before.as_deref().map(str::as_bytes));
            Step::new(root, &change.path, expected, change.after.as_deref().map(str::as_bytes))
        })
        .collect::<Result<_, _>>()?;
    commit(steps)
}

/// The files that the last export left in a folder, as `sha256sum` writes them.
pub const FOLDER_RECORD: &str = "dall-export.sha256";

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Files that the previous export left in `folder` and this one does not have.
/// One that somebody changed since is theirs, and stays.
fn retired_files(folder: &Path, files: &BTreeMap<String, Vec<u8>>) -> Vec<(String, Vec<u8>)> {
    let record = fs::read_to_string(folder.join(FOLDER_RECORD)).unwrap_or_default();
    record
        .lines()
        .filter_map(|line| line.split_once("  "))
        .filter(|(_, path)| !files.contains_key(*path) && *path != FOLDER_RECORD)
        .filter_map(|(digest, path)| {
            let file = folder.join(safe_relative(path)?);
            refuse_model_source(&file).ok()?;
            // Nor through a link to another folder.
            let inside = file.parent()?.canonicalize().ok()?.starts_with(folder.canonicalize().ok()?);
            let is_file = fs::symlink_metadata(&file).is_ok_and(|found| found.is_file());
            let bytes = (inside && is_file).then(|| fs::read(&file).ok()).flatten()?;
            (sha256(&bytes) == digest).then(|| (path.to_string(), bytes))
        })
        .collect()
}

/// Write the files of a derived folder, all or none, and remove those that the
/// previous export wrote and are no longer part of it. Its other files stay.
pub fn write_folder(folder: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let retired = retired_files(folder, files);
    let record: String = files.iter().map(|(path, bytes)| format!("{}  {path}
", sha256(bytes))).collect();
    let mut steps = Vec::with_capacity(files.len() + retired.len() + 1);
    // First what goes: where case does not count, a new file can have its name.
    for (path, bytes) in &retired {
        steps.push(Step::new(folder, path, Expected::Content(Some(bytes)), None).map_err(|failure| failure.message)?);
    }
    let record = (FOLDER_RECORD, record.as_bytes());
    for (path, bytes) in files.iter().map(|(path, bytes)| (path.as_str(), bytes.as_slice())).chain([record]) {
        let step = Step::new(folder, path, Expected::Anything, Some(bytes))
            .map_err(|failure| failure.message)?;
        refuse_model_source(&step.destination)?;
        steps.push(step);
    }
    commit(steps).map_err(|failure| failure.message)?;
    for (path, _) in &retired {
        // Only the folders that were left empty can be removed.
        for parent in Path::new(path).ancestors().skip(1).filter(|parent| !parent.as_os_str().is_empty()) {
            let _ = fs::remove_dir(folder.join(parent));
        }
    }
    Ok(())
}

fn refuse_model_source(path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if DocumentFormat::from_path(&name).is_some() || name == "documentall.toml" {
        return Err(format!(
            "Refusing to overwrite a model source with an export: {}",
            path.display()
        ));
    }
    Ok(())
}

/// Write a derived artifact to a user-chosen path (which may be outside the
/// project): all of it, or the previous one stays. Model sources are never a
/// valid destination.
pub fn write_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Through a link, what is replaced is the file and not the link.
    let destination = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    refuse_model_source(path)?;
    refuse_model_source(&destination)?;
    let exists = fs::symlink_metadata(&destination).is_ok();
    if exists && !destination.is_file() {
        // A device, a pipe or a link to nothing: there is no copy to keep.
        return fs::write(path, bytes).map_err(|err| format!("Could not write {}: {err}", path.display()));
    }
    let name = path.display().to_string();
    commit(vec![Step::at(&name, destination, Expected::Anything, Some(bytes))]).map_err(|failure| failure.message)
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

/// Resolve the `--ops` path. A relative one is of the project and cannot leave
/// it, not even by a link. An absolute one is any file that the caller names:
/// operations are usually written in a temporary folder.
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
            "--ops path cannot contain '..': {raw} (use an absolute path, or `dall apply ... < FILE`)"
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
    if !requested.is_absolute() && !canonical.starts_with(root) {
        return Err(FsError::usage(format!(
            "--ops path is outside the project root: {raw} (use an absolute path, or `dall apply ... < FILE`)"
        )));
    }
    if !canonical.is_file() {
        return Err(FsError::io(format!("--ops path is not a file: {raw}")));
    }
    Ok(canonical)
}

/// Text of any file that the caller names, or of stdin (`-`).
pub fn read_text(file: &Path) -> Result<String, String> {
    if file.as_os_str() == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text).map(|_| text)
    } else {
        fs::read_to_string(file)
    }
    .map_err(|err| err.to_string())
}

/// Read operations JSON from stdin (`-`) or from a file.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            path: path.to_string(),
            before: before.map(str::to_string),
            after: after.map(str::to_string),
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_batch_over_other_content_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a"), "a").unwrap();
        fs::write(root.path().join("b"), "edited").unwrap();
        for stale in [
            change("b", Some("b"), Some("new")),
            change("b", Some("b"), None),
            change("b", None, Some("new")),
            change("c", Some("c"), Some("new")),
        ] {
            let changes = [change("a", Some("a"), Some("new")), stale];
            let failure = apply_changes(root.path(), &changes).unwrap_err();
            assert_eq!(failure.code, E_REVISION_CONFLICT);
            assert_eq!(names(root.path()), ["a", "b"]);
            assert_eq!(fs::read(root.path().join("a")).unwrap(), b"a");
            assert_eq!(fs::read(root.path().join("b")).unwrap(), b"edited");
        }
    }

    #[test]
    fn a_backup_that_cannot_be_restored_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let mut steps = Vec::new();
        for path in ["a", "b"] {
            fs::write(root.path().join(path), path).unwrap();
            let mut step = Step::new(root.path(), path, Expected::Anything, Some(b"new")).unwrap();
            step.stage().unwrap();
            step.back_up("0").unwrap();
            step.publish().unwrap();
            steps.push(step);
        }
        // Nothing can take the place of a folder with files.
        fs::remove_file(root.path().join("a")).unwrap();
        fs::create_dir_all(root.path().join("a/files")).unwrap();

        let failure = roll_back(&steps, Diagnostic::error("E-IO", "it failed", "b"));
        assert_eq!(fs::read(root.path().join("b")).unwrap(), b"b");
        assert_eq!(names(root.path()), [".a.bak.0", "a", "b"]);
        assert_eq!(fs::read(root.path().join(".a.bak.0")).unwrap(), b"a");
        assert!(failure.message.starts_with("it failed; a could not be restored"));
        assert!(failure.message.contains(".a.bak.0"), "{}", failure.message);
    }

    #[cfg(unix)]
    #[test]
    fn only_one_writer_has_the_project() {
        let root = tempfile::tempdir().unwrap();
        let brief = Duration::from_millis(30);
        let first = lock_within(root.path(), brief).unwrap();
        let start = Instant::now();
        let busy = lock_within(root.path(), brief).unwrap_err();
        assert_eq!(busy.code, E_PROJECT_BUSY);
        assert!(start.elapsed() >= brief);
        // Whoever waits gets its turn as soon as the other ends.
        let path = root.path().to_path_buf();
        let waiting = std::thread::spawn(move || lock_project(&path).is_ok());
        sleep(brief);
        drop(first);
        assert!(waiting.join().unwrap());
    }
}
