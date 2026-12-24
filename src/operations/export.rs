//! Versioned export (`documentall.export/v1`): a deterministic, complete
//! projection of a loaded project for read-only consumers such as the viewer.
//!
//! The canonical surface is JSONL: one self-describing record per line, in a
//! fixed order (`manifest`, `profile`, `node`*, `relation`*, `diagnostic`*,
//! `gap`*). The same project and the same `as_of` always produce the same
//! bytes, so the export carries no wall-clock timestamp.
//!
//! Compatibility: adding records or keys is allowed within version 1;
//! removing or changing the meaning of one requires bumping
//! [`EXPORT_VERSION`]. Consumers must reject unknown major versions.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::adapters::workspace::{file_size_under_root, project_revision, LoadedProject};
use crate::domain::evidence::Evidence;
use crate::domain::identity::{
    explicit_flag, explicit_hash, explicit_nid, is_reserved_field, node_hash, FLAG_VALUES,
    RESERVED_FIELDS,
};
use crate::domain::model::{Diagnostic, Field, Node, Severity, Span, Value};
use crate::domain::profile::{
    CoverageKind, CoverageRule, FieldDef, FieldType, Profile, TypeDef, DEFAULT_ACK_LIMIT, STD_SOURCE_TYPE,
};
use crate::operations::ack::AckIndex;
use crate::operations::fmt::plan_format;
use crate::operations::query::{
    display_value, extract_mentions, field_text, source_status_label, value_kind,
};
use crate::operations::validate::{coverage_gaps, source_status, validate_project};

pub const EXPORT_FORMAT: &str = "documentall.export";
pub const EXPORT_VERSION: u32 = 1;
/// Version of the profile language (`_type`/`_field`/`_coverage`).
pub const PROFILE_VERSION: u32 = 2;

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
}

#[derive(Clone, Debug, Serialize)]
pub struct ManifestRecord {
    pub format: &'static str,
    pub export_version: u32,
    pub profile_version: u32,
    pub project: String,
    pub revision: String,
    pub as_of: String,
    pub generator: Generator,
    pub counts: Counts,
    /// Files `fmt --check` would report.
    pub noncanonical_files: Vec<String>,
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
    pub coverage: Vec<CoverageRule>,
    /// Reading of a standard-library role (or role-less field) from its target.
    pub inverse_roles: BTreeMap<&'static str, &'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldRecord {
    pub key: String,
    pub value_kind: &'static str,
    /// Editable value: raw text, or the target ID for references.
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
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
    pub kind: String,
    pub title: Option<String>,
    pub nid: String,
    pub hash: String,
    pub local_hash: String,
    pub subtree_hash: String,
    pub ack: Option<String>,
    pub ack_status: &'static str,
    pub needs_ack: bool,
    pub flag: Option<String>,
    /// What its `_test` point to, and its state.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<Evidence>,
    pub file: String,
    pub span: Span,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub fields: Vec<FieldRecord>,
    pub assets: Vec<AssetRecord>,
    /// Resolved free-text `@ID` mentions; not typed relations.
    pub mentions: Vec<MentionRecord>,
    /// Derived status of external source nodes; `null` for any other node.
    pub source_status: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelationRecord {
    pub from: String,
    pub from_nid: String,
    pub field: String,
    pub role: Option<String>,
    pub to: String,
    pub to_nid: String,
    pub target_kind: String,
    /// Name of the relation read from its target, when the vocabulary has one.
    pub inverse_role: Option<&'static str>,
    /// Zero-based position among the values of `field` in `from`.
    pub occurrence: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct GapRecord {
    pub rule: String,
    pub kind: CoverageKind,
    pub severity: Severity,
    /// Node that does not satisfy the rule.
    pub source: String,
    pub source_kind: String,
    /// Kinds that would satisfy the rule.
    pub missing: Vec<String>,
    pub field: Option<String>,
    /// Condition limiting the rule, e.g. `status=approved`.
    pub scope: Option<String>,
    pub file: String,
    pub message: String,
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
}

/// Inverse reading of the standard-library vocabulary, by role or (for
/// references without role) by field name.
const INVERSE_ROLES: &[(&str, &str)] = &[
    ("actor", "performs"),
    ("actors", "participates_in"),
    ("applies_to", "governed_by"),
    ("constrained_by", "constrains"),
    ("depends_on", "required_by"),
    ("derives_from", "derives"),
    ("evidence", "evidence_for"),
    ("follows", "followed_by"),
    ("from", "origin_of"),
    ("next", "preceded_by"),
    ("outgoing", "reached_from"),
    ("provided_interfaces", "provided_by"),
    ("refines", "refined_by"),
    ("relates", "related_to"),
    ("relates_to", "related_to"),
    ("represents", "represented_by"),
    ("required_interfaces", "required_by"),
    ("satisfies", "satisfied_by"),
    ("shows", "shown_in"),
    ("source", "source_of"),
    ("supersedes", "superseded_by"),
    ("testcase", "testcase_for"),
    ("to", "destination_of"),
    ("verifies", "verified_by"),
];

/// Only fields declared by the standard library have a known inverse; project
/// fields export `null` rather than a guess.
fn inverse_role(def: Option<&FieldDef>, field: &str, role: Option<&str>) -> Option<&'static str> {
    if !def?.origin.starts_with("_std::") {
        return None;
    }
    let name = role.unwrap_or(field);
    INVERSE_ROLES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, inverse)| *inverse)
}

/// The part of the vocabulary that belongs to the types in use.
fn inverse_roles(profile: &Profile) -> BTreeMap<&'static str, &'static str> {
    let fields = || {
        profile
            .types
            .values()
            .flat_map(|def| &def.fields)
            .filter(|(_, def)| def.field_type == FieldType::Ref && def.origin.starts_with("_std::"))
    };
    INVERSE_ROLES
        .iter()
        .copied()
        .filter(|(name, _)| {
            fields().any(|(field, def)| field == name || def.roles.iter().any(|role| role == name))
        })
        .collect()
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
    let (value, role) = match &field.value {
        Value::Ref { id, role } => (id.clone(), role.clone()),
        other => (display_value(other), None),
    };
    FieldRecord {
        key: field.key.clone(),
        value_kind: value_kind(&field.value),
        value,
        role,
        span: field.span,
    }
}

fn asset_records(project: &LoadedProject, node: &Node) -> Vec<AssetRecord> {
    node.fields
        .iter()
        .filter_map(|field| {
            let is_asset = field_def(project, node, &field.key)
                .is_some_and(|def| def.field_type == FieldType::Asset);
            match &field.value {
                Value::String { value } if is_asset => Some(AssetRecord {
                    field: field.key.clone(),
                    path: value.clone(),
                    url: asset_url(value),
                    media_type: media_type(value),
                    bytes: file_size_under_root(&project.root_dir, value),
                }),
                _ => None,
            }
        })
        .collect()
}

fn mention_records(node: &Node, by_id: &HashMap<&str, &Node>) -> Vec<MentionRecord> {
    let mut out: Vec<MentionRecord> = Vec::new();
    for field in &node.fields {
        let (Value::String { value } | Value::Prose { value }) = &field.value else {
            continue;
        };
        for target in extract_mentions(value) {
            let repeated = out
                .iter()
                .any(|seen| seen.field == field.key && seen.target == target);
            if !repeated && by_id.contains_key(target.as_str()) {
                out.push(MentionRecord {
                    field: field.key.clone(),
                    target,
                });
            }
        }
    }
    out
}

fn gap_records(project: &LoadedProject, by_id: &HashMap<&str, &Node>) -> Vec<GapRecord> {
    coverage_gaps(project)
        .into_iter()
        .map(|gap| {
            let source = gap.diagnostic.node.clone().unwrap_or_default();
            let missing = match gap.rule.kind {
                CoverageKind::RequiresChild => gap.rule.child_type.iter().cloned().collect(),
                CoverageKind::RequiresIncoming => gap.rule.from_types.clone(),
                CoverageKind::RequiresRef => gap
                    .rule
                    .source_type
                    .as_deref()
                    .and_then(|kind| project.profile.types.get(kind))
                    .zip(gap.rule.field.as_deref())
                    .and_then(|(type_def, field)| type_def.fields.get(field))
                    .map(|def| def.targets.clone())
                    .unwrap_or_default(),
            };
            let scope = gap
                .rule
                .when_field
                .as_ref()
                .map(|field| match &gap.rule.when_value {
                    Some(value) => format!("{field}={value}"),
                    None => field.clone(),
                });
            GapRecord {
                rule: gap.rule.name.clone(),
                kind: gap.rule.kind,
                severity: gap.rule.severity,
                source_kind: by_id
                    .get(source.as_str())
                    .map(|node| node.kind.clone())
                    .unwrap_or_default(),
                source,
                missing,
                field: gap.rule.field.clone(),
                scope,
                file: gap.diagnostic.file,
                message: gap.diagnostic.message,
            }
        })
        .collect()
}

/// Build every export record in canonical order.
pub fn build_export(project: &LoadedProject, as_of: &str) -> Vec<Record> {
    let nodes = project.all_nodes();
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
    for (node, ack) in nodes.iter().zip(acks.entries()) {
        let nid = explicit_nid(node).unwrap_or("").to_string();
        let local_hash = node_hash(node);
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
                target_kind: target_node
                    .map(|node| node.kind.clone())
                    .unwrap_or_default(),
                inverse_role: inverse_role(
                    field_def(project, node, &field.key),
                    &field.key,
                    role.as_deref(),
                ),
                occurrence: *occurrence,
            });
            *occurrence += 1;
        }
        node_records.push(NodeRecord {
            id: node.id.clone(),
            kind: node.kind.clone(),
            title: field_text(node, "title"),
            hash: explicit_hash(node).unwrap_or(&local_hash).to_string(),
            nid,
            local_hash,
            subtree_hash: ack.subtree_hash.clone(),
            ack: ack.ack.clone(),
            ack_status: ack.status.label(),
            needs_ack: ack.needs_ack,
            flag: explicit_flag(node).map(str::to_string),
            tests: project.evidence(node),
            file: node.file.clone(),
            span: node.span,
            parent: parents.get(node.id.as_str()).map(|id| id.to_string()),
            children: node.children.iter().map(|child| child.id.clone()).collect(),
            fields: node
                .fields
                .iter()
                .filter(|field| !is_reserved_field(&field.key))
                .map(field_record)
                .collect(),
            assets: asset_records(project, node),
            mentions: mention_records(node, &by_id),
            source_status: (node.kind == STD_SOURCE_TYPE)
                .then(|| source_status_label(&source_status(project, node, Some(as_of)))),
        });
    }

    let diagnostics = validate_project(project, Some(as_of));
    let gaps = gap_records(project, &by_id);
    let noncanonical_files = plan_format(project, None)
        .map(|changes| changes.into_iter().map(|change| change.path).collect())
        .unwrap_or_else(|errors| errors.into_iter().map(|error| error.file).collect());

    let mut records =
        Vec::with_capacity(2 + node_records.len() + relations.len() + diagnostics.len());
    records.push(Record::Manifest(ManifestRecord {
        format: EXPORT_FORMAT,
        export_version: EXPORT_VERSION,
        profile_version: PROFILE_VERSION,
        project: project.profile.project.clone(),
        revision: project_revision(project),
        as_of: as_of.to_string(),
        generator: Generator {
            name: "dall",
            version: env!("CARGO_PKG_VERSION"),
        },
        counts: Counts {
            files: project.files.len(),
            nodes: node_records.len(),
            relations: relations.len(),
            diagnostics: diagnostics.len(),
            gaps: gaps.len(),
        },
        noncanonical_files,
    }));
    let profile = project.profile_in_use();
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
        inverse_roles: inverse_roles(&profile),
        types: profile.types,
        coverage: profile.coverage,
    }));
    records.extend(node_records.into_iter().map(Record::Node));
    records.extend(relations.into_iter().map(Record::Relation));
    records.extend(diagnostics.into_iter().map(Record::Diagnostic));
    records.extend(gaps.into_iter().map(Record::Gap));
    records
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

/// Paths declared by asset fields: the only project files a viewer may serve.
pub fn declared_assets(project: &LoadedProject) -> Vec<String> {
    let mut paths: Vec<String> = project
        .all_nodes()
        .into_iter()
        .flat_map(|node| asset_records(project, node))
        .map(|asset| asset.path)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}
