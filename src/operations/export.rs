//! Export (`documentall.export`): a deterministic, complete
//! projection of a loaded project for read-only consumers such as the viewer.
//!
//! The canonical surface is JSONL: one self-describing record per line, in a
//! fixed order (`manifest`, `profile`, `node`*, `relation`*, `diagnostic`*,
//! `gap`*, `check`*). The same project always produces the same
//! bytes, so the export carries no wall-clock timestamp.
//!
//! It has no version of its own: the viewer travels in the same binary, and
//! `generator` says which `dall` wrote it. Consumers ignore what they do not
//! know.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::adapters::workspace::{asset_path, LoadedProject};
use crate::domain::evidence::Evidence;
use crate::domain::identity::{
    explicit_flag, explicit_nid, is_reserved_field, node_hash, FLAG_VALUES,
    RESERVED_FIELDS,
};
use crate::domain::model::{Diagnostic, Field, Node, Severity, Span, Value};
use crate::domain::source::DocumentFormat;
use crate::domain::profile::{
    CheckKind, FieldDef, FieldType, TypeDef, DEFAULT_ACK_LIMIT,
};
use crate::operations::ack_index::AckIndex;
use crate::operations::fmt::plan_format;
use crate::operations::filter::Filter;
use crate::operations::query::{field_text, written_value};
use crate::operations::validate::{check_answers, check_gaps, AnswerStatus, CheckAnswer};

pub const EXPORT_FORMAT: &str = "documentall.export";
/// Version of the profile language (`_type`/`_field`/`_check`) and of the names
/// of the records.
pub const PROFILE_VERSION: u32 = 4;

#[derive(Clone, Debug, Serialize)]
pub struct Generator {
    pub name: &'static str,
    pub version: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct Counts {
    pub files: usize,
    pub nodes: usize,
    pub relations: usize,
    pub diagnostics: usize,
    pub gaps: usize,
    pub checks: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManifestRecord {
    pub format: &'static str,
    pub profile_version: u32,
    pub project: String,
    pub revision: String,
    pub generator: Generator,
    pub counts: Counts,
    /// Files that `fmt` would rewrite.
    pub noncanonical_files: Vec<String>,
    /// What the documents of the export answer to, if it does not have all.
    #[serde(skip_serializing_if = "Filter::is_empty")]
    pub filter: Filter,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProfileRecord {
    /// Files with definitions, whatever they declare.
    pub files: Vec<String>,
    pub ack_limit: u64,
    /// Document where reading starts, when configured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    pub reserved_fields: &'static [&'static str],
    pub flag_values: &'static [&'static str],
    pub types: BTreeMap<String, TypeDef>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldRecord {
    pub field: String,
    /// As `apply` takes it.
    pub value: Value,
    pub span: Span,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetRecord {
    pub field: String,
    /// Project-relative path exactly as declared.
    pub path: String,
    /// Logical URL, relative to the consumer's base.
    pub url: String,
    pub media_type: &'static str,
    pub bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MentionRecord {
    pub field: String,
    pub target: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct NodeRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub nid: String,
    pub hash: String,
    pub subtree_hash: String,
    pub ack: Option<String>,
    pub ack_status: &'static str,
    /// It is stale only because its `_ack` has the previous version of the hash.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ack_outdated: bool,
    pub needs_ack: bool,
    pub flag: Option<String>,
    /// What its `_test` point to, and its state.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<Evidence>,
    pub file: String,
    pub span: Span,
    pub parent: Option<String>,
    /// A child stored as a physical root, possibly in the same file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    pub children: Vec<String>,
    pub fields: Vec<FieldRecord>,
    pub assets: Vec<AssetRecord>,
    /// Resolved free-text `@ID` mentions; not typed relations.
    pub mentions: Vec<MentionRecord>,
    /// Mentioned IDs that are not nodes and nobody has accepted as text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelationRecord {
    pub from: String,
    pub from_nid: String,
    pub field: String,
    pub role: Option<String>,
    pub to: String,
    pub to_nid: String,
    pub target_type: String,
    /// Zero-based position among the values of `field` in `from`.
    pub occurrence: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct GapRecord {
    /// Name of the check, and type that declares it.
    pub check: String,
    pub origin: String,
    pub kind: CheckKind,
    pub severity: Severity,
    /// Node that does not meet it.
    pub source: String,
    pub source_type: String,
    /// Types that would meet it.
    pub missing: Vec<String>,
    pub field: Option<String>,
    /// Condition limiting the check, e.g. `status=approved`.
    pub scope: Option<String>,
    pub file: String,
    pub message: String,
}

/// A check fails when some document does, and says nothing without documents
/// at its stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Fails,
    /// Nobody looked at the evidence of some document.
    Unchecked,
    Passes,
    NotApplicable,
}

/// A check of a type that has documents, answered for each of them.
#[derive(Clone, Debug, Serialize)]
pub struct CheckRecord {
    #[serde(rename = "type")]
    pub kind: String,
    pub check: String,
    pub state: CheckState,
    pub answers: Vec<CheckAnswer>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "record", rename_all = "snake_case")]
pub enum Record {
    Manifest(ManifestRecord),
    Profile(ProfileRecord),
    Node(NodeRecord),
    Relation(RelationRecord),
    Diagnostic(Diagnostic),
    Gap(GapRecord),
    Check(CheckRecord),
}

/// Conservative media type by extension. Active content (HTML, scripts) is
/// deliberately reported as plain text.
pub fn media_type(path: &str) -> &'static str {
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "txt" | "md" | "rst" | "csv" | "xml" | "bpmn" | "yaml" | "yml" | "toml" | "puml"
        | "mmd" | "html" | "htm" | "js" | "css" | "log" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Logical asset URL: `asset/` plus the percent-encoded declared path.
pub fn asset_url(path: &str) -> String {
    let mut out = String::from("asset/");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn field_def<'p>(project: &'p LoadedProject, node: &Node, key: &str) -> Option<&'p FieldDef> {
    project.profile.types.get(&node.kind)?.fields.get(key)
}

fn field_record(field: &Field) -> FieldRecord {
    FieldRecord { field: field.key.clone(), value: written_value(&field.value), span: field.span }
}

fn is_markdown_prose(project: &LoadedProject, node: &Node, field: &Field) -> bool {
    field_def(project, node, &field.key).is_some_and(|def| {
        def.field_type == FieldType::Prose
            && matches!(def.format.as_deref(), None | Some("markdown"))
    })
}

/// Destinations of Markdown links and images, inline or by reference, leaving
/// code alone.
fn markdown_targets(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let line_end = |from: usize| text[from..].find('\n').map_or(text.len(), |at| from + at);
    let mut out = Vec::new();
    let mut labels = BTreeSet::new();
    let mut definitions: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    let mut fence: Option<(u8, usize)> = None;
    while i < bytes.len() {
        if i == 0 || bytes[i - 1] == b'\n' {
            let end = line_end(i);
            let start = i + bytes[i..end].iter().take_while(|&&b| b == b' ').count();
            let content = if start - i <= 3 { &text[start..end] } else { "" };
            let mark = fence_mark(content);
            if let Some((open, count)) = fence {
                // Only a fence with nothing after it closes the block.
                if mark.is_some_and(|(marker, run)| {
                    marker == open && run >= count && content[run..].trim().is_empty()
                }) {
                    fence = None;
                }
                i = end + 1;
                continue;
            }
            if mark.is_some() {
                fence = mark;
                i = end + 1;
                continue;
            }
            if let Some((label, target)) = markdown_definition(content) {
                if !definitions.iter().any(|(known, _)| *known == label) {
                    definitions.push((label, target));
                }
                i = end + 1;
                continue;
            }
        }
        if bytes[i] == b'`' {
            i = code_span_end(text, i);
            continue;
        }
        if bytes[i] == b'[' {
            if let Some((label, end)) = markdown_label(&text[i..]) {
                if bytes.get(i + end) != Some(&b'(') {
                    labels.insert(label);
                }
            }
        }
        if bytes[i] == b']' && bytes.get(i + 1) == Some(&b'(') {
            let line = text[..i].rfind('\n').map_or(0, |at| at + 1);
            if text[line..i].contains('[') {
                if let Some((target, end)) = markdown_destination(text, i + 2) {
                    if !target.is_empty() {
                        out.push(target);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    // A definition that nothing uses is not a link.
    out.extend(definitions.into_iter().filter(|(label, _)| labels.contains(label)).map(|(_, target)| target));
    out
}

/// Marker and length of the fence that a line opens or closes with, if any.
fn fence_mark(line: &str) -> Option<(u8, usize)> {
    let marker = *line.as_bytes().first().filter(|&&b| b == b'`' || b == b'~')?;
    let run = line.bytes().take_while(|&b| b == marker).count();
    // With more backticks in the line, it is code inside a paragraph.
    (run >= 3 && !(marker == b'`' && line[run..].contains('`'))).then_some((marker, run))
}

/// Index after the code that the backticks at `from` open, or after them when
/// nothing closes them in their paragraph.
fn code_span_end(text: &str, from: usize) -> usize {
    let run_at = |at: usize| text[at..].bytes().take_while(|&b| b == b'`').count();
    let run = run_at(from);
    let end = text[from..].find("\n\n").map_or(text.len(), |at| from + at);
    let mut i = from + run;
    while let Some(at) = text[i..end].find('`') {
        let close = run_at(i + at);
        i += at + close;
        if close == run {
            return i;
        }
    }
    from + run
}

/// The label in brackets that `text` starts with, as references compare it, and
/// the index after it.
fn markdown_label(text: &str) -> Option<(String, usize)> {
    let inside = text.strip_prefix('[')?;
    let end = inside.find([']', '['])?;
    if !inside[end..].starts_with(']') {
        return None;
    }
    let label = inside[..end].split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (!label.is_empty()).then_some((label, end + 2))
}

/// Label and destination of a line such as `[label]: path "title"`.
fn markdown_definition(line: &str) -> Option<(String, String)> {
    let (label, end) = markdown_label(line)?;
    let rest = line[end..].strip_prefix(':')?.trim_start();
    let target = match rest.strip_prefix('<') {
        Some(inside) => inside.split_once('>')?.0,
        None => rest.split_whitespace().next()?,
    };
    (!target.is_empty()).then(|| (label, target.to_string()))
}

/// Destination after `](` and the index just past the closing `)`.
fn markdown_destination(text: &str, from: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut j = from;
    while j < len && matches!(bytes[j], b' ' | b'\t') {
        j += 1;
    }
    if j >= len {
        return None;
    }
    let target = if bytes[j] == b'<' {
        j += 1;
        let start = j;
        while j < len && bytes[j] != b'>' && bytes[j] != b'\n' {
            j += 1;
        }
        if j >= len || bytes[j] != b'>' {
            return None;
        }
        let target = text[start..j].to_string();
        j += 1;
        target
    } else {
        let start = j;
        let mut depth = 0usize;
        while j < len {
            match bytes[j] {
                b'\\' if j + 1 < len => j += 2,
                b'(' => {
                    depth += 1;
                    j += 1;
                }
                b')' if depth > 0 => {
                    depth -= 1;
                    j += 1;
                }
                b')' | b' ' | b'\t' | b'\n' | b'\r' => break,
                _ => j += 1,
            }
        }
        text[start..j].to_string()
    };
    while j < len && matches!(bytes[j], b' ' | b'\t' | b'\n' | b'\r') {
        j += 1;
    }
    if j < len && bytes[j] == b')' {
        return Some((target, j + 1));
    }
    let end = match bytes.get(j).copied() {
        Some(b'"') | Some(b'\'') => bytes[j],
        Some(b'(') => b')',
        _ => return None,
    };
    j += 1;
    while j < len {
        if bytes[j] == b'\\' && j + 1 < len {
            j += 2;
            continue;
        }
        if bytes[j] == end {
            j += 1;
            break;
        }
        if bytes[j] == b'\n' && end != b')' {
            return None;
        }
        j += 1;
    }
    while j < len && matches!(bytes[j], b' ' | b'\t' | b'\n' | b'\r') {
        j += 1;
    }
    (j < len && bytes[j] == b')').then(|| (target, j + 1))
}

/// Project file named by a relative Markdown link or image, from the file of the node.
fn markdown_asset_path(node: &Node, target: &str) -> Option<String> {
    let raw = target.trim();
    if raw.is_empty() || raw.starts_with(['/', '\\', '#', '?']) || raw.starts_with("//") {
        return None;
    }
    if let Some(colon) = raw.find(':') {
        let scheme = &raw[..colon];
        if scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            return None;
        }
    }
    let path = raw.split(['#', '?']).next()?;
    if path.is_empty() {
        return None;
    }
    let decoded = crate::adapters::http::percent_decode(path)?;
    if decoded.contains('\\') || decoded.starts_with('/') {
        return None;
    }
    let dir = node.file.rsplit_once('/').map_or("", |(dir, _)| dir);
    let joined = if dir.is_empty() {
        decoded
    } else {
        format!("{dir}/{decoded}")
    };
    let normalized = asset_path(&joined)?;
    let hidden = normalized.split('/').any(|part| part.starts_with('.'));
    if hidden || normalized == "documentall.toml" || DocumentFormat::from_path(&normalized).is_some() {
        return None;
    }
    Some(normalized)
}

fn asset_records(project: &LoadedProject, node: &Node) -> Vec<AssetRecord> {
    let mut records: Vec<AssetRecord> = node
        .fields
        .iter()
        .filter_map(|field| {
            let is_asset = field_def(project, node, &field.key)
                .is_some_and(|def| def.field_type == FieldType::Asset);
            match &field.value {
                Value::String { value } if is_asset => Some(AssetRecord {
                    field: field.key.clone(),
                    path: value.clone(),
                    // Browsers resolve `..` before asking for it.
                    url: asset_url(asset_path(value).as_deref().unwrap_or(value)),
                    media_type: media_type(value),
                    bytes: project.asset_size(value),
                }),
                _ => None,
            }
        })
        .collect();
    let declared: BTreeSet<String> = records
        .iter()
        .filter_map(|asset| asset_path(&asset.path))
        .collect();
    for field in &node.fields {
        if !is_markdown_prose(project, node, field) {
            continue;
        }
        let text = match &field.value {
            Value::Prose { value } | Value::String { value } => value,
            _ => continue,
        };
        for target in markdown_targets(text) {
            let Some(path) = markdown_asset_path(node, &target) else {
                continue;
            };
            if declared.contains(&path) || records.iter().any(|asset| asset.path == path) {
                continue;
            }
            let Some(bytes) = project.asset_size(&path) else {
                continue;
            };
            records.push(AssetRecord {
                field: field.key.clone(),
                path: path.clone(),
                url: asset_url(&path),
                media_type: media_type(&path),
                bytes: Some(bytes),
            });
        }
    }
    records
}

fn mention_records(project: &LoadedProject, node: &Node, by_id: &HashMap<&str, &Node>) -> Vec<MentionRecord> {
    let mut out: Vec<MentionRecord> = Vec::new();
    for field in &node.fields {
        for target in project.mentions(node, field) {
            let repeated = out
                .iter()
                .any(|seen| seen.field == field.key && seen.target == target);
            if !repeated && by_id.contains_key(target) {
                out.push(MentionRecord {
                    field: field.key.clone(),
                    target: target.to_string(),
                });
            }
        }
    }
    out
}

fn gap_records(project: &LoadedProject, by_id: &HashMap<&str, &Node>) -> Vec<GapRecord> {
    check_gaps(project)
        .into_iter()
        .map(|gap| {
            let source = gap.diagnostic.node.clone().unwrap_or_default();
            let source_type = by_id.get(source.as_str()).map(|node| node.kind.clone()).unwrap_or_default();
            let missing = match gap.check.kind {
                CheckKind::Child => gap.check.child.iter().cloned().collect(),
                CheckKind::Incoming => gap.check.from.clone(),
                CheckKind::Field => project
                    .profile
                    .types
                    .get(&source_type)
                    .zip(gap.check.field.as_ref())
                    .and_then(|(def, field)| def.fields.get(field))
                    .map(|def| def.targets.clone())
                    .unwrap_or_default(),
                CheckKind::Test => Vec::new(),
            };
            GapRecord {
                check: gap.name.to_string(),
                origin: gap.check.origin.clone(),
                kind: gap.check.kind,
                severity: gap.diagnostic.severity,
                source,
                source_type,
                missing,
                field: gap.diagnostic.field,
                scope: gap.check.scope(),
                file: gap.diagnostic.file,
                message: gap.diagnostic.message,
            }
        })
        .collect()
}

fn check_records(project: &LoadedProject, is_asked: impl Fn(&str) -> bool) -> Vec<CheckRecord> {
    check_answers(project)
        .into_iter()
        .map(|mut found| {
            found.answers.retain(|answer| is_asked(&answer.node));
            found
        })
        .filter(|found| !found.answers.is_empty())
        .map(|found| {
            let any = |wanted: &[AnswerStatus]| found.answers.iter().any(|answer| wanted.contains(&answer.status));
            let state = if any(&[AnswerStatus::Missing, AnswerStatus::Failed]) {
                CheckState::Fails
            } else if any(&[AnswerStatus::Unchecked]) {
                CheckState::Unchecked
            } else if any(&[AnswerStatus::Met]) {
                CheckState::Passes
            } else {
                CheckState::NotApplicable
            };
            CheckRecord { kind: found.kind.to_string(), check: found.name.to_string(), state, answers: found.answers }
        })
        .collect()
}

/// Project the selected documents directly. A short inventory should not have
/// to construct a viewer bundle, render every prose field or format every file.
pub(crate) fn project_columns(
    project: &LoadedProject,
    filter: &Filter,
    select: &[String],
) -> Result<Vec<serde_json::Value>, Diagnostic> {
    use serde_json::{json, Value as Json};

    let properties = [
        "id",
        "type",
        "title",
        "nid",
        "hash",
        "subtree_hash",
        "ack",
        "ack_status",
        "needs_ack",
        "flag",
        "tests",
        "file",
        "span",
        "parent",
        "external",
        "children",
        "fields",
        "assets",
        "mentions",
        "unresolved",
    ];
    for key in select {
        if !properties.contains(&key.as_str())
            && !project.profile.types.values().any(|def| def.fields.contains_key(key))
        {
            return Err(Diagnostic::error("E-FIELD-UNKNOWN", format!("Unknown node property or field '{key}' in --select"), "")
                .on_field(key));
        }
    }
    let wants = |name: &str| select.iter().any(|key| key == name);
    let acks = ["subtree_hash", "ack", "ack_status", "needs_ack", "unresolved"]
        .into_iter()
        .any(wants)
        .then(|| AckIndex::build(project));
    let mut by_id = HashMap::new();
    let mut parents = HashMap::new();
    let mut physical = HashSet::new();
    if wants("external") {
        physical.extend(project.files.iter().flat_map(|file| file.roots()).map(|node| node.id.as_str()));
    }
    if wants("parent") || wants("external") || wants("mentions") {
        for node in project.all_nodes() {
            by_id.insert(node.id.as_str(), node);
            parents.extend(node.children.iter().map(|child| (child.id.as_str(), node.id.as_str())));
        }
    }
    let mut rows = Vec::new();
    for node in filter.select(&project.profile, project.roots()) {
        let ack = || acks.as_ref().and_then(|index| index.entry(&node.id)).expect("indexed document");
        let mut row = serde_json::Map::new();
        for key in select {
            let value = match key.as_str() {
                "id" => json!(node.id),
                "type" => json!(node.kind),
                "title" => json!(field_text(node, "title")),
                "nid" => json!(explicit_nid(node)),
                "hash" => json!(node_hash(node)),
                "subtree_hash" => json!(ack().subtree_hash),
                "ack" => json!(ack().ack),
                "ack_status" => json!(ack().status),
                "needs_ack" => json!(ack().needs_ack),
                "flag" => json!(explicit_flag(node)),
                "tests" => json!(project.evidence(node)),
                "file" => json!(node.file),
                "span" => json!(node.span),
                "parent" => json!(parents.get(node.id.as_str())),
                "external" => json!(parents.contains_key(node.id.as_str()) && physical.contains(node.id.as_str())),
                "children" => json!(node.children.iter().map(|child| &child.id).collect::<Vec<_>>()),
                "fields" => json!(node
                    .fields
                    .iter()
                    .filter(|f| !is_reserved_field(&f.key))
                    .map(field_record)
                    .collect::<Vec<_>>()),
                "assets" => json!(asset_records(project, node)),
                "mentions" => json!(mention_records(project, node, &by_id)),
                "unresolved" => json!(ack().unresolved),
                name => {
                    let mut values: Vec<_> = node
                        .fields
                        .iter()
                        .filter(|f| f.key == name)
                        .map(|field| match &field.value {
                            Value::Ref { .. } => json!(field.value),
                            other => json!(crate::operations::query::display_value(other)),
                        })
                        .collect();
                    if values.len() > 1 || field_def(project, node, name).is_some_and(|def| def.many) {
                        Json::Array(values)
                    } else {
                        values.pop().unwrap_or(Json::Null)
                    }
                }
            };
            row.insert(key.clone(), value);
        }
        rows.push(Json::Object(row));
    }
    Ok(rows)
}

/// Build every export record in canonical order, with the revision and the
/// diagnostics that were already computed for the project. With a filter, only
/// those of the documents that it asks for.
pub fn build_export(
    project: &LoadedProject,
    revision: &str,
    diagnostics: &[Diagnostic],
    filter: &Filter,
) -> Result<Vec<Record>, Vec<Diagnostic>> {
    let nodes = project.all_nodes();
    let written: Vec<&str> = nodes.iter().map(|node| node.kind.as_str()).collect();
    filter.check(&project.profile, &written)?;
    let roots = project.roots();
    let physical: HashSet<_> =
        project.files.iter().flat_map(|file| file.roots()).map(|root| root.id.as_str()).collect();
    let asked: HashSet<&str> =
        filter.select(&project.profile, roots).into_iter().map(|node| node.id.as_str()).collect();
    let is_asked = |id: &str| filter.is_empty() || asked.contains(id);
    let mut by_id: HashMap<&str, &Node> = HashMap::with_capacity(nodes.len());
    let mut parents: HashMap<&str, &str> = HashMap::with_capacity(nodes.len());
    for node in &nodes {
        by_id.entry(node.id.as_str()).or_insert(node);
        for child in &node.children {
            parents.entry(child.id.as_str()).or_insert(node.id.as_str());
        }
    }
    let acks = AckIndex::build(project);

    let mut node_records = Vec::with_capacity(nodes.len());
    let mut relations = Vec::new();
    // `AckIndex::entries` follows the same pre-order as `all_nodes`.
    for (node, ack) in nodes.iter().zip(acks.entries()).filter(|(node, _)| is_asked(&node.id)) {
        let nid = explicit_nid(node).unwrap_or("").to_string();
        let mut occurrences: HashMap<&str, usize> = HashMap::new();
        for field in &node.fields {
            let Value::Ref { id: target, role } = &field.value else {
                continue;
            };
            let occurrence = occurrences.entry(field.key.as_str()).or_insert(0);
            let target_node = by_id.get(target.as_str());
            relations.push(RelationRecord {
                from: node.id.clone(),
                from_nid: nid.clone(),
                field: field.key.clone(),
                role: role.clone(),
                to: target.clone(),
                to_nid: target_node
                    .and_then(|node| explicit_nid(node))
                    .unwrap_or("")
                    .to_string(),
                target_type: target_node
                    .map(|node| node.kind.clone())
                    .unwrap_or_default(),
                occurrence: *occurrence,
            });
            *occurrence += 1;
        }
        node_records.push(NodeRecord {
            id: node.id.clone(),
            kind: node.kind.clone(),
            title: field_text(node, "title"),
            hash: node_hash(node),
            nid,
            subtree_hash: ack.subtree_hash.clone(),
            ack: ack.ack.clone(),
            ack_status: ack.status.label(),
            ack_outdated: ack.outdated,
            needs_ack: ack.needs_ack,
            flag: explicit_flag(node).map(str::to_string),
            tests: project.evidence(node),
            file: node.file.clone(),
            span: node.span,
            parent: parents.get(node.id.as_str()).map(|id| id.to_string()),
            external: parents.contains_key(node.id.as_str()) && physical.contains(node.id.as_str()),
            children: node.children.iter().map(|child| child.id.clone()).collect(),
            fields: node
                .fields
                .iter()
                .filter(|field| !is_reserved_field(&field.key))
                .map(field_record)
                .collect(),
            assets: asset_records(project, node),
            mentions: mention_records(project, node, &by_id),
            unresolved: ack.unresolved.clone(),
        });
    }

    let mut gaps = gap_records(project, &by_id);
    gaps.retain(|gap| is_asked(&gap.source));
    let checks = check_records(project, is_asked);
    let diagnostics: Vec<&Diagnostic> = diagnostics
        .iter()
        .filter(|found| filter.is_empty() || found.node.as_deref().is_some_and(is_asked))
        .collect();
    let noncanonical_files = plan_format(project, None)
        .map(|changes| changes.into_iter().map(|change| change.path).collect())
        .unwrap_or_else(|errors| errors.into_iter().map(|error| error.file).collect());

    let mut records =
        Vec::with_capacity(2 + node_records.len() + relations.len() + diagnostics.len());
    records.push(Record::Manifest(ManifestRecord {
        format: EXPORT_FORMAT,
        profile_version: PROFILE_VERSION,
        project: project.profile.project.clone(),
        revision: revision.to_string(),
        generator: Generator {
            name: "dall",
            version: env!("CARGO_PKG_VERSION"),
        },
        counts: Counts {
            files: node_records.iter().map(|node| node.file.as_str()).collect::<HashSet<_>>().len(),
            nodes: node_records.len(),
            relations: relations.len(),
            diagnostics: diagnostics.len(),
            gaps: gaps.len(),
            checks: checks.len(),
        },
        noncanonical_files,
        filter: filter.clone(),
    }));
    let mut profile = project.profile_in_use();
    if !filter.is_empty() {
        profile.types.retain(|name, _| node_records.iter().any(|node| node.kind == *name));
    }
    records.push(Record::Profile(ProfileRecord {
        files: project
            .profile_files
            .iter()
            .map(|file| file.path.clone())
            .collect(),
        ack_limit: project.profile.ack_limit.unwrap_or(DEFAULT_ACK_LIMIT),
        start: project.config.start.clone(),
        reserved_fields: RESERVED_FIELDS,
        flag_values: FLAG_VALUES,
        types: profile.types,
    }));
    records.extend(node_records.into_iter().map(Record::Node));
    records.extend(relations.into_iter().map(Record::Relation));
    records.extend(diagnostics.into_iter().cloned().map(Record::Diagnostic));
    records.extend(gaps.into_iter().map(Record::Gap));
    records.extend(checks.into_iter().map(Record::Check));
    Ok(records)
}

/// Serialize records as JSONL: one compact object per line, LF terminated.
pub fn to_jsonl(records: &[Record]) -> Result<String, String> {
    let mut out = String::new();
    for record in records {
        let line = serde_json::to_string(record).map_err(|err| err.to_string())?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

/// Paths declared by asset fields, each with the file of the project that it
/// names: the only ones that a viewer may serve.
pub fn declared_assets(project: &LoadedProject) -> BTreeMap<String, String> {
    project
        .all_nodes()
        .into_iter()
        .flat_map(|node| asset_records(project, node))
        .filter_map(|asset| Some((asset_path(&asset.path)?, asset.path)))
        .map(|(file, declared)| (declared, file))
        .collect()
}
