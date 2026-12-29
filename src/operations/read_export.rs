//! The inverse of [`super::export`]: a project in memory from the records of
//! its export, to ask it the same questions without its files.
//!
//! It is only for reading. The nodes and the types are rebuilt; what depends on
//! files that the export does not have is taken as it says ([`Exported`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value as Json;

use crate::adapters::workspace::{Exported, ExportedNode, LoadedFile, LoadedProject};
use crate::domain::evidence::Evidence;
use crate::domain::identity::{set_ack, set_flag, set_hash, set_nid};
use crate::domain::model::{Diagnostic, Field, Node, Span, Value};
use crate::domain::profile::{Profile, ProjectConfig, Registry, TypeDef, CONFIG_FILE, DEFAULT_ACK_LIMIT};
use crate::domain::source::DocumentFormat;
use crate::domain::syntax::MAX_DEPTH;
use crate::operations::export::{EXPORT_FORMAT, PROFILE_VERSION};
use crate::operations::filter::Filter;

#[derive(Deserialize)]
struct Manifest {
    project: String,
    revision: String,
    counts: Counts,
    #[serde(default)]
    filter: Filter,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Counts {
    nodes: usize,
    relations: usize,
    diagnostics: usize,
    gaps: usize,
    checks: usize,
}

#[derive(Deserialize)]
struct Types {
    ack_limit: u64,
    start: Option<String>,
    types: BTreeMap<String, TypeDef>,
}

#[derive(Deserialize)]
struct ReadNode {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    nid: String,
    hash: String,
    subtree_hash: String,
    ack: Option<String>,
    #[serde(default)]
    ack_outdated: bool,
    flag: Option<String>,
    #[serde(default)]
    tests: Vec<Evidence>,
    file: String,
    span: Span,
    parent: Option<String>,
    #[serde(default)]
    external: bool,
    children: Vec<String>,
    fields: Vec<ReadField>,
}

#[derive(Deserialize)]
struct ReadField {
    field: String,
    value: Value,
    span: Span,
}

#[derive(Deserialize)]
struct ReadGap {
    source: String,
    message: String,
}

fn typed<T: DeserializeOwned>(number: usize, record: Json) -> Result<T, String> {
    serde_json::from_value(record).map_err(|err| format!("line {number} is not a valid record: {err}"))
}

/// The project that `text`, the output of `dall export`, describes, and its
/// revision. Anything that is not a whole export of this version is an error:
/// a part of a project would answer as if the rest did not exist.
pub fn read_export(text: &str) -> Result<(LoadedProject, String), String> {
    let mut manifest: Option<Manifest> = None;
    let mut types: Option<Types> = None;
    let mut nodes: Vec<ReadNode> = Vec::new();
    let mut exported = Exported::default();
    let mut found = Counts { nodes: 0, relations: 0, diagnostics: 0, gaps: 0, checks: 0 };
    for (index, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let number = index + 1;
        let record: Json = match serde_json::from_str(line) {
            Ok(record) => record,
            Err(_) if manifest.is_none() => return Err(not_an_export()),
            Err(err) => return Err(format!("line {number} is not JSON, so it is not complete: {err}")),
        };
        let kind = record["record"].as_str().unwrap_or_default().to_string();
        if manifest.is_none() {
            if kind != "manifest" || record["format"] != EXPORT_FORMAT {
                return Err(not_an_export());
            }
            let version = &record["profile_version"];
            if *version != PROFILE_VERSION {
                return Err(format!(
                    "it has version {version} of the export and this dall reads {PROFILE_VERSION}: use the dall that wrote it ({})",
                    record["generator"]["version"].as_str().unwrap_or("unknown")
                ));
            }
            let read: Manifest = typed(number, record)?;
            if !read.filter.is_empty() {
                return Err("it only has some documents of the project: export it without filters".to_string());
            }
            manifest = Some(read);
            continue;
        }
        match kind.as_str() {
            "manifest" => return Err(format!("line {number} starts another export")),
            "profile" => types = Some(typed(number, record)?),
            "node" => {
                found.nodes += 1;
                nodes.push(typed(number, record)?);
            }
            "relation" => found.relations += 1,
            "diagnostic" => {
                found.diagnostics += 1;
                exported.diagnostics.push(typed::<Diagnostic>(number, record)?);
            }
            "gap" => {
                found.gaps += 1;
                let gap: ReadGap = typed(number, record)?;
                exported.gaps.insert((gap.source, gap.message));
            }
            "check" => found.checks += 1,
            // As every consumer of the export does.
            _ => {}
        }
    }
    let manifest = manifest.ok_or_else(not_an_export)?;
    let types = types.ok_or("it has no 'profile' record, so it is not complete")?;
    if found != manifest.counts {
        return Err("it does not have as many records as its manifest says, so it is not complete".to_string());
    }

    let (roots, forest) = trees(nodes, &mut exported)?;
    let config = ProjectConfig {
        name: manifest.project.clone(),
        format: DocumentFormat::default(),
        ack_limit: None,
        start: types.start.clone(),
        tests: BTreeMap::new(),
    };
    let profile = Profile {
        project: manifest.project,
        // The export has the limit in force, which can be the default one.
        ack_limit: Some(types.ack_limit).filter(|limit| *limit != DEFAULT_ACK_LIMIT),
        start: types.start,
        types: types.types,
    };
    let project = LoadedProject {
        root_dir: PathBuf::new(),
        profile,
        config,
        config_path: CONFIG_FILE.to_string(),
        config_bytes: String::new(),
        profile_files: Vec::new(),
        files: files(roots),
        forest: Some(forest),
        tests: BTreeMap::new(),
        registry: Registry::default(),
        file_digests: BTreeMap::new(),
        pending: BTreeMap::new(),
        exported: Some(exported),
    };
    Ok((project, manifest.revision))
}

fn not_an_export() -> String {
    "it is not the output of `dall export`".to_string()
}

/// The roots of the files, without what they hold, and the logical trees.
fn trees(nodes: Vec<ReadNode>, exported: &mut Exported) -> Result<(Vec<Node>, Vec<Node>), String> {
    let mut roots = Vec::new();
    let mut forest = Vec::new();
    let known: BTreeSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    if known.len() != nodes.len() {
        return Err("it has several nodes with the same ID".to_string());
    }
    // The nodes come before their children. Backwards, those are ready, with
    // their height; and a node cannot be inside itself.
    let mut ready: BTreeMap<String, (Node, String, usize)> = BTreeMap::new();
    for read in nodes.into_iter().rev() {
        let mut node = Node {
            kind: read.kind,
            id: read.id,
            components: Vec::new(),
            span: read.span,
            header_span: Span::default(),
            fields: read
                .fields
                .into_iter()
                .map(|field| Field {
                    key: field.field,
                    value: field.value,
                    span: field.span,
                    key_span: Span::default(),
                    value_span: Span::default(),
                })
                .collect(),
            children: Vec::new(),
            file: read.file,
        };
        set_nid(&mut node, &read.nid);
        set_hash(&mut node, &read.hash);
        if let Some(ack) = &read.ack {
            set_ack(&mut node, ack);
        }
        set_flag(&mut node, read.flag.as_deref());
        if read.external || read.parent.is_none() {
            roots.push(node.clone());
        }
        let mut height = 1;
        for child in &read.children {
            let (child, _, below) = ready
                .remove(child)
                .filter(|(_, parent, _)| *parent == node.id)
                .ok_or_else(|| format!("the children of '{}' do not agree with its nodes", node.id))?;
            height = height.max(below + 1);
            node.children.push(child);
        }
        if height > MAX_DEPTH {
            return Err(format!("its nodes are nested more than {MAX_DEPTH} levels"));
        }
        let state = ExportedNode { evidence: read.tests, subtree_hash: read.subtree_hash, outdated: read.ack_outdated };
        exported.nodes.insert(node.id.clone(), state);
        match read.parent {
            Some(parent) => drop(ready.insert(node.id.clone(), (node, parent, height))),
            None => forest.push(node),
        }
    }
    if let Some((node, parent, _)) = ready.into_values().next() {
        return Err(format!("'{}' is in '{parent}', which does not have it", node.id));
    }
    roots.reverse();
    forest.reverse();
    Ok((roots, forest))
}

fn files(roots: Vec<Node>) -> Vec<LoadedFile> {
    let mut files: BTreeMap<String, LoadedFile> = BTreeMap::new();
    for root in roots {
        match files.get_mut(&root.file) {
            Some(file) => file.extra_roots.push(root),
            None => {
                let path = root.file.clone();
                let file =
                    LoadedFile { path: path.clone(), bytes: String::new(), imports: Vec::new(), root, extra_roots: Vec::new() };
                files.insert(path, file);
            }
        }
    }
    files.into_values().collect()
}
