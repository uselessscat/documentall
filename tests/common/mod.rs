//! Helpers shared by every suite.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use documentall::format::serialize_file;
use documentall::identity::{explicit_nid, generate_nid, materialize_hash, set_nid};
use documentall::model::Node;
use documentall::syntax::parse_file_str;
use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub const AS_OF: &str = "2026-12-24";

pub fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// One of the complete example projects: `library` or `demo`.
pub fn project_dir(name: &str) -> PathBuf {
    repo("tests/fixtures/projects").join(name)
}

/// Temporary directory removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn empty() -> Self {
        let path = std::env::temp_dir().join(format!(
            "documentall-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// A disposable copy of an example project.
    pub fn copy_of(name: &str) -> Self {
        let dir = Self::empty();
        copy_dir(&project_dir(name), dir.path());
        dir
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }

    pub fn write(&self, file: &str, content: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

/// Write a document with its identity filled in and its hashes up to date.
pub fn write_doc(project: &TempDir, file: &str, source: &str) {
    fn stamp(node: &mut Node) {
        if explicit_nid(node).is_none() {
            set_nid(node, &generate_nid().unwrap());
        }
        node.children.iter_mut().for_each(stamp);
        materialize_hash(node);
    }
    let mut parsed = parse_file_str(file, source).unwrap();
    stamp(&mut parsed.root);
    project.write(file, &serialize_file(&parsed).unwrap());
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

pub fn dall(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dall"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

pub fn dall_ok(root: &Path, args: &[&str]) -> String {
    let output = dall(root, args);
    assert!(
        output.status.success(),
        "dall {args:?} failed: {:.2000}{:.2000}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

pub fn export(root: &Path) -> String {
    dall_ok(root, &["export", "--jsonl", "--as-of", AS_OF])
}

pub fn records(jsonl: &str) -> Vec<Value> {
    jsonl
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub fn node<'a>(records: &'a [Value], id: &str) -> &'a Value {
    records
        .iter()
        .find(|record| record["record"] == "node" && record["id"] == id)
        .unwrap_or_else(|| panic!("node {id} not exported"))
}

pub fn parse_json(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not valid JSON: {err}\nstdout:\n{stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

pub fn exit_code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}
