//! Running `dall` inside a project and preparing its documents.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

use documentall::format::serialize_file;
use documentall::identity::{explicit_nid, materialize_hash, set_nid};
use documentall::model::Node;
use documentall::syntax::parse_file_str;

pub fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dall"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

pub fn write_ops(root: &Path, name: &str, ops: Value) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, serde_json::to_string(&ops).unwrap()).unwrap();
    path
}

pub fn stamp_missing(node: &mut Node, seed: &str, counter: &mut usize) {
    if explicit_nid(node).is_none() {
        let mut hasher = Sha256::new();
        hasher.update(seed.as_bytes());
        hasher.update(b"\0");
        hasher.update(counter.to_string().as_bytes());
        hasher.update(b"\0");
        hasher.update(node.kind.as_bytes());
        hasher.update(b"\0");
        hasher.update(node.id.as_bytes());
        *counter += 1;
        let nid = format!("n_{}", &hex::encode(hasher.finalize())[..32]);
        set_nid(node, &nid);
    }
    for child in &mut node.children {
        stamp_missing(child, seed, counter);
    }
    materialize_hash(node);
}

pub fn canonicalize_source(rel: &str, source: &str) -> String {
    let mut parsed = parse_file_str(rel, source).expect("fixture source should parse");
    let mut counter = 0usize;
    stamp_missing(&mut parsed.root, rel, &mut counter);
    serialize_file(&parsed).expect("fixture source should serialize")
}

pub fn write_doc(root: &Path, rel: &str, source: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, canonicalize_source(rel, source)).unwrap();
}

pub fn rewrite_doc(root: &Path, rel: &str, transform: impl FnOnce(&str) -> String) {
    let path = root.join(rel);
    let original = fs::read_to_string(&path).unwrap();
    let changed = transform(&original);
    let mut parsed = parse_file_str(rel, &changed).unwrap_or_else(|errors| {
        panic!("rewritten {rel} does not parse: {errors:?}\n---\n{changed}")
    });
    let mut counter = 0usize;
    stamp_missing(&mut parsed.root, rel, &mut counter);
    fs::write(path, serialize_file(&parsed).unwrap()).unwrap();
}
