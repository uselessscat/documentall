//! Declarative project profile (v2) and the embedded standard library.
//!
//! A v2 project has no reserved directory: the engine scans every `.dall` file
//! under the project root and classifies it by its root kind:
//!
//! ```text
//! documentall.toml        # project config: name, format, ack_limit
//! types/library.dall         # root `_type library::fr { ... }`
//! requirements/FR-07.dall # root `fr FR-07 { ... }` (document)
//! ```
//!
//! Profile definitions (`_type`, with its `_field` and `_check`) may live in any path. Type names
//! are canonical and global: `fr`, `library::fr`, `_std::docs::fr`. Namespaces only
//! apply to types; instance IDs stay global and unqualified.
//!
//! `_std` is reserved: only the embedded standard library may declare types
//! inside it, and user files must `use` a std type before
//! mentioning it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, Serializer};

use crate::domain::evidence::{is_strategy_name, StrategyConfig, StrategyKind, Unlinked};
use crate::domain::identity::RESERVED_TEST;
use crate::domain::model::{
    line_col, Diagnostic, Field, Import, Node, ParsedFile, Severity, Span, Value,
};
use crate::domain::prose;
use crate::domain::source::DocumentFormat;
use crate::domain::syntax::{
    is_bare_value, is_canonical_name, is_instance_id, parse_file_str, PROFILE_KIND_CHECK,
    PROFILE_KIND_FIELD, PROFILE_KIND_TYPE, RESERVED_NAMESPACE,
};

pub const CONFIG_FILE: &str = "documentall.toml";
/// Default maximum number of nodes a single `ack` invocation may acknowledge
/// when `documentall.toml` does not declare `ack_limit` (and `--limit` is not
/// given). Exceeding the effective limit is `E-ACK-LIMIT` and writes nothing.
pub const DEFAULT_ACK_LIMIT: u64 = 30;
pub const STD_NAMESPACE: &str = "_std::docs";
/// Canonical name of the standard-library external source type.
pub const STD_SOURCE_TYPE: &str = "_std::docs::source";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    String,
    Prose,
    Scalar,
    Enum,
    Date,
    Number,
    Bool,
    Asset,
    Ref,
    External,
}

/// Who answers a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    /// The document, with a field that is not empty.
    Field,
    /// Its children.
    Child,
    /// Other documents, with a reference to it.
    Incoming,
    /// A strategy of `documentall.toml`, about what its `_test` names.
    Test,
}

impl CheckKind {
    /// Any name that is not one of the engine is a strategy of the project.
    pub fn of(strategy: &str) -> Self {
        match strategy {
            "field" => Self::Field,
            "child" => Self::Child,
            "incoming" => Self::Incoming,
            _ => Self::Test,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDef {
    #[serde(rename = "kind")]
    pub field_type: FieldType,
    /// Registered prose format (see [`super::prose`]); only prose has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    pub required: bool,
    pub many: bool,
    pub values: Vec<String>,
    pub targets: Vec<String>,
    pub roles: Vec<String>,
    pub acyclic: bool,
    /// Canonical name of the type that declared this field.
    pub origin: String,
    /// Place among the fields of its type: those of its components first, and
    /// each group as it was written. Not every reader of JSON keeps the order
    /// of the keys, so it is also said.
    pub position: usize,
}

/// Fields in the order in which they were declared, which is how they are read.
fn in_declared_order<S: Serializer>(fields: &BTreeMap<String, FieldDef>, serializer: S) -> Result<S::Ok, S::Error> {
    let mut ordered: Vec<_> = fields.iter().collect();
    ordered.sort_by_key(|(_, field)| field.position);
    serializer.collect_map(ordered)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TypeDef {
    pub label: Option<String>,
    /// Canonical component types, lexicographically sorted.
    pub components: Vec<String>,
    #[serde(serialize_with = "in_declared_order")]
    pub fields: BTreeMap<String, FieldDef>,
    /// Allowed child types (canonical, sorted, deduplicated). Empty means the
    /// type accepts no children.
    pub children: Vec<String>,
    /// What its documents must have, its own checks and those of its components.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub checks: BTreeMap<String, CheckDef>,
    /// Strategies that the `_test` of its documents can use: those of its
    /// checks, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// Canonical names of the local types nested inside this type.
    pub local_types: Vec<String>,
    /// Owning type of a local type (`None` for global types).
    pub owner: Option<String>,
    /// Project file that declares it (`None` for the standard library).
    pub file: Option<String>,
    /// Span of its declaration, for diagnostics.
    #[serde(skip)]
    pub span: Span,
}

impl PartialEq for TypeDef {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label
            && self.components == other.components
            && self.fields == other.fields
            && self.children == other.children
            && self.checks == other.checks
            && self.tests == other.tests
            && self.local_types == other.local_types
            && self.owner == other.owner
            && self.file == other.file
    }
}

impl Eq for TypeDef {}

/// `_check <name>` of a type: a question to each of its documents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckDef {
    pub kind: CheckKind,
    pub strategy: String,
    /// Field that must have a value or, for `incoming`, that must refer to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child: Option<String>,
    /// Types whose references count; none means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
    /// Evidence that may be given but is not asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_field: Option<String>,
    /// Any of them; none means that the field has a value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when_value: Vec<String>,
    pub severity: Severity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Canonical name of the type that declared this check.
    pub origin: String,
}

impl CheckDef {
    /// Condition that limits it, e.g. `status=approved|implemented`.
    pub fn scope(&self) -> Option<String> {
        let field = self.when_field.as_ref()?;
        Some(if self.when_value.is_empty() { field.clone() } else { format!("{field}={}", self.when_value.join("|")) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub project: String,
    pub ack_limit: Option<u64>,
    /// Document where reading starts ("where to begin").
    pub start: Option<String>,
    pub types: BTreeMap<String, TypeDef>,
}

impl Profile {
    /// Whether a document of type `kind` is valid where `wanted` is asked for:
    /// `*`, its own type, or one that it is composed from, at any depth. Only
    /// the declaration counts, never having the same fields.
    pub fn accepts(&self, wanted: &str, kind: &str) -> bool {
        wanted == "*"
            || wanted == kind
            || self
                .types
                .get(kind)
                .is_some_and(|def| def.components.iter().any(|component| self.accepts(wanted, component)))
    }

    /// Whether `@ID` in a text field is a mention: code has its own `@`, and
    /// reserved fields point to other things.
    pub fn has_mentions(&self, kind: &str, field: &str) -> bool {
        let def = self.types.get(kind).and_then(|def| def.fields.get(field));
        !field.starts_with('_') && def.and_then(|def| def.format.as_deref()) != Some("code")
    }

    /// Project types that no document uses, directly or as a component of
    /// another type. Standard-library definitions do not count.
    pub fn unused_types(&self, node_kinds: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<&str> {
        let mut used: BTreeSet<String> = BTreeSet::new();
        for kind in node_kinds {
            let kind = kind.as_ref();
            if self.types.contains_key(kind) {
                used.insert(kind.to_string());
            }
        }
        // A type that a composed type builds on is in use, even if no
        // document names it directly.
        for def in self.types.values() {
            for component in &def.components {
                if self.types.contains_key(component) {
                    used.insert(component.clone());
                }
            }
        }
        self.types
            .iter()
            .filter(|(name, def)| def.file.is_some() && !used.contains(name.as_str()))
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// The profile without the standard-library definitions the project does
    /// not use. The library only saves writing common types: what nobody uses
    /// is not part of the project and no output shows it.
    pub fn in_use<'a>(&self, node_kinds: impl IntoIterator<Item = &'a str>) -> Profile {
        let is_std = |name: &str| name.starts_with("_std::");
        let mut used: BTreeSet<&str> = BTreeSet::new();
        let mut pending: Vec<&str> = Vec::new();
        for kind in node_kinds {
            pending.extend(self.types.get_key_value(kind).map(|(name, _)| name.as_str()));
        }
        for (name, def) in self.types.iter().filter(|(name, _)| !is_std(name)) {
            pending.push(name);
            let targets = def
                .fields
                .values()
                .filter(|field| !is_std(&field.origin))
                .flat_map(|field| &field.targets);
            pending.extend(targets.map(String::as_str));
            let checks = def.checks.values().filter(|check| !is_std(&check.origin));
            pending.extend(checks.flat_map(|check| check.from.iter().chain(&check.child)).map(String::as_str));
        }
        while let Some(name) = pending.pop() {
            if !used.insert(name) {
                continue;
            }
            let Some(def) = self.types.get(name) else {
                continue;
            };
            pending.extend(def.children.iter().chain(&def.owner).map(String::as_str));
        }
        // Components give labels and origins, but nobody writes them as such.
        let mut shown = used.clone();
        let mut pending: Vec<&str> = used.into_iter().collect();
        while let Some(def) = pending.pop().and_then(|name| self.types.get(name)) {
            for component in &def.components {
                if shown.insert(component) {
                    pending.push(component);
                }
            }
        }
        Profile {
            project: self.project.clone(),
            ack_limit: self.ack_limit,
            start: self.start.clone(),
            types: self
                .types
                .iter()
                .filter(|(name, _)| shown.contains(name.as_str()))
                .map(|(name, def)| (name.clone(), def.clone()))
                .collect(),
        }
    }
}

/// Project configuration parsed from `documentall.toml`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectConfig {
    pub name: String,
    pub format: DocumentFormat,
    pub ack_limit: Option<u64>,
    /// Node ID of the document where reading starts.
    pub start: Option<String>,
    /// Strategies of `_test`, by name.
    pub tests: BTreeMap<String, StrategyConfig>,
}

#[derive(Clone, Copy, Debug)]
pub struct Dialect {
    pub parse_code: &'static str,
    pub invalid_code: &'static str,
    pub reserved_code: &'static str,
    pub is_stdlib: bool,
}

pub const USER_DIALECT: Dialect = Dialect {
    parse_code: "E-PROFILE-PARSE",
    invalid_code: "E-PROFILE-INVALID",
    reserved_code: "E-PROFILE-RESERVED",
    is_stdlib: false,
};

pub const STDLIB_DIALECT: Dialect = Dialect {
    parse_code: "E-STDLIB-PARSE",
    invalid_code: "E-STDLIB-INVALID",
    reserved_code: "E-STDLIB-INVALID",
    is_stdlib: true,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    format: DocumentFormat,
    #[serde(default)]
    ack_limit: Option<i64>,
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    tests: BTreeMap<String, RawStrategy>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStrategy {
    kind: String,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    command: Vec<String>,
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default)]
    unlinked: Option<String>,
}

/// Seconds that a program may take when its strategy does not say it.
const DEFAULT_TIMEOUT: u64 = 60;
/// The most that it may say: a day.
const MAX_TIMEOUT: u64 = 24 * 60 * 60;

/// Check `[tests.<name>]`.
fn parse_strategy(name: &str, raw: RawStrategy) -> Result<StrategyConfig, String> {
    if !is_strategy_name(name) {
        return Err("its name must be a lowercase word".to_string());
    }
    if CheckKind::of(name) != CheckKind::Test {
        return Err("'field', 'child' and 'incoming' are strategies of the engine: use another name".to_string());
    }
    let Some(kind) = StrategyKind::parse(&raw.kind) else {
        return Err(format!(
            "unknown kind '{}', expected code, file, url, command, junit or lcov",
            raw.kind
        ));
    };
    let root = raw.root.unwrap_or_else(|| ".".to_string());
    if !is_plain_path(&root, true) || !raw.paths.iter().all(|path| is_plain_path(path, false)) {
        return Err("'root' and 'paths' must be relative, and only 'root' may contain '..'".to_string());
    }
    if raw.paths.is_empty() == kind.has_paths() {
        return Err("kinds code, junit and lcov, and no other, need 'paths'".to_string());
    }
    let is_command = kind == StrategyKind::Command;
    let runnable = raw.command.first().is_some_and(|program| !program.trim().is_empty());
    if is_command != runnable || (!is_command && (!raw.command.is_empty() || raw.timeout.is_some())) {
        return Err("kind command, and no other, needs 'command' with a program and its arguments, and may have 'timeout'".to_string());
    }
    if raw.timeout.is_some_and(|seconds| !(1..=MAX_TIMEOUT).contains(&seconds)) {
        return Err(format!("'timeout' must be between 1 and {MAX_TIMEOUT} seconds"));
    }
    if raw.min.is_some() != (kind == StrategyKind::Lcov)
        || raw.min.is_some_and(|min| !(0.0..=100.0).contains(&min))
    {
        return Err("kind lcov, and no other, needs a 'min' between 0 and 100".to_string());
    }
    let unlinked = match (raw.unlinked.as_deref(), kind) {
        (None, _) => Unlinked::default(),
        (Some("warning"), StrategyKind::Code) => Unlinked::Warning,
        (Some("error"), StrategyKind::Code) => Unlinked::Error,
        _ => return Err("kind code, and no other, may have 'unlinked', which is \"warning\" or \"error\"".to_string()),
    };
    Ok(StrategyConfig {
        kind,
        root,
        paths: raw.paths,
        command: raw.command,
        timeout: raw.timeout.unwrap_or(DEFAULT_TIMEOUT),
        min: raw.min.unwrap_or_default(),
        unlinked,
    })
}

/// Relative path written with `/`; only `root` may climb with `..`.
fn is_plain_path(path: &str, climbs: bool) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && (climbs || !matches!(part, "." | "..")))
}

/// The configuration with `start` pointing to `new`, if it pointed to `old`.
/// Everything else stays as it was written.
pub fn rename_start(source: &str, old: &str, new: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Start {
        start: Option<toml::Spanned<String>>,
    }
    let start = toml::from_str::<Start>(source).ok()?.start.filter(|start| start.get_ref() == old)?;
    let mut out = source.to_string();
    out.replace_range(start.span(), &format!("\"{new}\""));
    Some(out)
}

/// Parse and validate `documentall.toml`.
pub fn parse_config(path: &str, source: &str) -> Result<ProjectConfig, Vec<Diagnostic>> {
    let raw: RawConfig = match toml::from_str(source) {
        Ok(raw) => raw,
        Err(err) => {
            return Err(vec![Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("invalid {CONFIG_FILE}: {err}"),
                path,
            )]);
        }
    };

    let mut diagnostics = Vec::new();
    let name = match raw.name {
        Some(name) if !name.trim().is_empty() => name,
        Some(_) => {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("{CONFIG_FILE} declares an empty 'name'"),
                path,
            ));
            String::new()
        }
        None => {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("{CONFIG_FILE} is missing the required key 'name'"),
                path,
            ));
            String::new()
        }
    };

    let ack_limit = match raw.ack_limit {
        Some(value) if value > 0 => Some(value as u64),
        Some(value) => {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("{CONFIG_FILE} declares an invalid 'ack_limit' ({value}); expected a positive integer"),
                path,
            ));
            None
        }
        None => None,
    };

    let start = match raw.start {
        Some(start) if !start.trim().is_empty() => Some(start),
        Some(_) => {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("{CONFIG_FILE} declares an empty 'start'"),
                path,
            ));
            None
        }
        None => None,
    };

    let mut tests = BTreeMap::new();
    for (name, strategy) in raw.tests {
        match parse_strategy(&name, strategy) {
            Ok(strategy) => drop(tests.insert(name, strategy)),
            Err(reason) => diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!("{CONFIG_FILE} declares an invalid [tests.{name}]: {reason}"),
                path,
            )),
        }
    }

    if diagnostics.is_empty() {
        Ok(ProjectConfig { name, format: raw.format, ack_limit, start, tests })
    } else {
        Err(diagnostics)
    }
}

fn profile_error(
    path: &str,
    source: &str,
    span: Span,
    code: &str,
    message: impl Into<String>,
) -> Diagnostic {
    let (line, column) = line_col(source, span.start);
    Diagnostic::error(code, message, path)
        .at_span(span)
        .at_line_col(line, column)
}

/// Profile nodes (`_type`, `_field`, `_check`) never carry `_ack`/`_flag`.
fn reject_profile_review_fields(
    path: &str,
    source: &str,
    node: &Node,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut nodes = Vec::new();
    node.walk(&mut nodes);
    for current in nodes {
        for field in &current.fields {
            let (code, what) = match field.key.as_str() {
                crate::domain::identity::RESERVED_ACK => ("E-ACK-PROFILE", "acknowledgements"),
                crate::domain::identity::RESERVED_FLAG => ("E-FLAG-PROFILE", "review flags"),
                _ => continue,
            };
            diagnostics.push(profile_error(
                path,
                source,
                field.span,
                code,
                format!(
                    "Profile node '{}' cannot declare '{}': {what} only exist on document nodes",
                    current.id, field.key
                ),
            ));
        }
    }
}

/// One `_type` declaration before name resolution and composition.
#[derive(Clone, Debug)]
pub struct RawTypeDef {
    pub name: String,
    pub owner: Option<String>,
    pub file: String,
    /// It comes with the engine, whatever the files of the project are called.
    pub is_stdlib: bool,
    pub header_span: Span,
    pub label: Option<String>,
    /// Published references declared alongside an embedded type.
    pub sources: Vec<String>,
    pub components: Vec<(String, Span)>,
    pub children: Vec<(String, Span)>,
    pub fields: BTreeMap<String, RawFieldDef>,
    pub checks: BTreeMap<String, RawCheckDef>,
    pub local_types: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct RawFieldDef {
    pub field_type: FieldType,
    pub format: Option<String>,
    pub required: bool,
    pub many: bool,
    pub values: Vec<String>,
    pub targets: Vec<(String, Span)>,
    pub roles: Vec<String>,
    pub acyclic: bool,
    pub span: Span,
}

/// A `_check` whose type names are still as written.
#[derive(Clone, Debug)]
pub struct RawCheckDef {
    pub check: CheckDef,
    pub child: Option<(String, Span)>,
    pub from: Vec<(String, Span)>,
    pub span: Span,
}

/// A file whose root nodes are `_type`.
#[derive(Clone, Debug)]
pub struct DefinitionFile {
    pub path: String,
    pub source: String,
    pub parsed: ParsedFile,
    pub dialect: Dialect,
}

impl DefinitionFile {
    pub fn is_stdlib(&self) -> bool {
        self.dialect.is_stdlib
    }
}

fn scalar_field_text(field: &Field) -> Option<&str> {
    match &field.value {
        Value::String { value } | Value::Bare { value } => Some(value.as_str()),
        _ => None,
    }
}

fn quoted_string_field_text(field: &Field) -> Option<&str> {
    match &field.value {
        Value::String { value } => Some(value.as_str()),
        _ => None,
    }
}

fn parse_meta_bool(
    path: &str,
    source: &str,
    field: &Field,
    owner: &str,
    dialect: Dialect,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<bool> {
    match scalar_field_text(field) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => {
            diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!("Field '{}' in {owner} must be true or false", field.key),
            ));
            None
        }
    }
}

/// Read a canonical type reference from a profile meta field.
fn name_ref(
    path: &str,
    source: &str,
    field: &Field,
    owner: &str,
    dialect: Dialect,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(String, Span)> {
    match &field.value {
        Value::Ref { .. } => {
            diagnostics.push(profile_error(
                path,
                source,
                field.span,
                "E-PROFILE-REF-NOT-ALLOWED",
                format!(
                    "Field '{}' in {owner} must be a canonical type name; '@' instance references are not allowed in profile declarations",
                    field.key
                ),
            ));
            None
        }
        Value::String { value } | Value::Bare { value } => {
            if value.is_empty() {
                diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    dialect.invalid_code,
                    format!("Field '{}' in {owner} cannot be empty", field.key),
                ));
                return None;
            }
            if value == "*" {
                return Some((value.clone(), field.span));
            }
            if !is_canonical_name(value) {
                diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    dialect.invalid_code,
                    format!(
                        "Field '{}' in {owner} is not a canonical type name: '{value}'",
                        field.key
                    ),
                ));
                return None;
            }
            Some((value.clone(), field.span))
        }
        _ => {
            diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!(
                    "Field '{}' in {owner} must be a canonical type name",
                    field.key
                ),
            ));
            None
        }
    }
}

/// Parse one definition file into raw type declarations.
pub fn parse_definition_file(
    file: &DefinitionFile,
) -> Result<Vec<RawTypeDef>, Vec<Diagnostic>> {
    let path = file.path.as_str();
    let source = file.source.as_str();
    let dialect = file.dialect;
    let mut diagnostics = Vec::new();
    let mut types = Vec::new();

    for root in file.parsed.roots() {
        // Profile nodes never carry the reserved document fields; `_ack`/`_flag` in
        // particular would be meaningless (definitions have no subtree of
        // documents to acknowledge).
        reject_profile_review_fields(path, source, root, &mut diagnostics);

        match root.kind.as_str() {
            PROFILE_KIND_TYPE => {
                parse_type_node(
                    path,
                    source,
                    root,
                    None,
                    &mut types,
                    &mut diagnostics,
                    dialect,
                );
            }
            other => diagnostics.push(profile_error(
                path,
                source,
                root.header_span,
                dialect.invalid_code,
                format!(
                    "Profile definition file must have root '{PROFILE_KIND_TYPE}' nodes, found '{other}'"
                ),
            )),
        }
    }

    if diagnostics.is_empty() {
        Ok(types)
    } else {
        Err(diagnostics)
    }
}

fn parse_type_node(
    path: &str,
    source: &str,
    node: &Node,
    owner: Option<&str>,
    out: &mut Vec<RawTypeDef>,
    diagnostics: &mut Vec<Diagnostic>,
    dialect: Dialect,
) {
    let start_errors = diagnostics.len();
    let declared = node.id.clone();
    let canonical = match owner {
        Some(owner) => {
            if declared.contains("::") {
                diagnostics.push(profile_error(
                    path,
                    source,
                    node.header_span,
                    dialect.invalid_code,
                    format!(
                        "Local type '{declared}' nested in '{owner}' must be a single name segment"
                    ),
                ));
            }
            format!("{owner}::{declared}")
        }
        None => declared.clone(),
    };

    if !dialect.is_stdlib && canonical.starts_with(&format!("{RESERVED_NAMESPACE}::")) {
        diagnostics.push(profile_error(
            path,
            source,
            node.header_span,
            "E-RESERVED-NAME",
            format!(
                "Type '{canonical}' cannot be declared by a project: the '{RESERVED_NAMESPACE}' namespace is reserved for the standard library"
            ),
        ));
    }

    let mut label: Option<String> = None;
    let mut seen_label = false;
    let mut sources = Vec::new();
    let mut children: Vec<(String, Span)> = Vec::new();
    let owner_label = format!("type '{canonical}'");

    for field in &node.fields {
        match field.key.as_str() {
            "label" => {
                if seen_label {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Type '{canonical}' declares 'label' more than once"),
                    ));
                } else {
                    seen_label = true;
                    match quoted_string_field_text(field) {
                        Some(value) => label = Some(value.to_string()),
                        None => diagnostics.push(profile_error(
                            path,
                            source,
                            field.span,
                            dialect.invalid_code,
                            format!("Field 'label' in {owner_label} must be a quoted string"),
                        )),
                    }
                }
            }
            "child" => {
                if let Some(reference) =
                    name_ref(path, source, field, &owner_label, dialect, diagnostics)
                {
                    children.push(reference);
                }
            }
            "source" if dialect.is_stdlib => match quoted_string_field_text(field) {
                Some(url)
                    if url
                        .strip_prefix("https://")
                        .is_some_and(|address| {
                            !address.is_empty() && !address.chars().any(char::is_whitespace)
                        }) =>
                {
                    sources.push(url.to_string());
                }
                _ => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    dialect.invalid_code,
                    format!("Field 'source' in {owner_label} must be a quoted HTTPS URL"),
                )),
            },
            RESERVED_TEST => diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!("'_test' is for documents: {owner_label} asks for evidence with '{PROFILE_KIND_CHECK} <name> {{ strategy: ... }}'"),
            )),
            other => diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!(
                    "Unknown meta field '{other}' in {owner_label} (declare fields with '{PROFILE_KIND_FIELD} <name> {{ ... }}')"
                ),
            )),
        }
    }

    let mut fields = BTreeMap::new();
    let mut checks = BTreeMap::new();
    let mut local_types = Vec::new();
    for child in &node.children {
        match child.kind.as_str() {
            PROFILE_KIND_FIELD => {
                if fields.contains_key(&child.id) {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        child.header_span,
                        dialect.invalid_code,
                        format!("Type '{canonical}' declares field '{}' more than once", child.id),
                    ));
                    continue;
                }
                if let Some(def) =
                    parse_meta_field(path, source, &canonical, child, dialect, diagnostics)
                {
                    fields.insert(child.id.clone(), def);
                }
            }
            PROFILE_KIND_CHECK => {
                if checks.contains_key(&child.id) {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        child.header_span,
                        dialect.invalid_code,
                        format!("Type '{canonical}' declares check '{}' more than once", child.id),
                    ));
                } else if let Some(check) = parse_check(path, source, &canonical, child, dialect, diagnostics) {
                    checks.insert(child.id.clone(), check);
                }
            }
            PROFILE_KIND_TYPE => {
                let before = out.len();
                parse_type_node(
                    path,
                    source,
                    child,
                    Some(&canonical),
                    out,
                    diagnostics,
                    dialect,
                );
                for local in out.iter().skip(before) {
                    local_types.push(local.name.clone());
                }
            }
            other => diagnostics.push(profile_error(
                path,
                source,
                child.header_span,
                dialect.invalid_code,
                format!(
                    "Type '{canonical}' may only contain '{PROFILE_KIND_FIELD}', '{PROFILE_KIND_CHECK}' and '{PROFILE_KIND_TYPE}' children, found '{other}'"
                ),
            )),
        }
    }

    let components: Vec<(String, Span)> = node
        .components
        .iter()
        .map(|component| (component.name.clone(), component.span))
        .collect();

    if diagnostics.len() == start_errors {
        out.push(RawTypeDef {
            name: canonical,
            owner: owner.map(str::to_string),
            file: path.to_string(),
            is_stdlib: dialect.is_stdlib,
            header_span: node.header_span,
            label,
            sources,
            components,
            children,
            fields,
            checks,
            local_types,
        });
    }
}

fn parse_meta_field(
    path: &str,
    source: &str,
    owner: &str,
    node: &Node,
    dialect: Dialect,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<RawFieldDef> {
    let start_errors = diagnostics.len();
    let field_name = node.id.as_str();
    if let Some(child) = node.children.first() {
        diagnostics.push(profile_error(
            path,
            source,
            child.header_span,
            dialect.invalid_code,
            format!("Field '{owner}.{field_name}' cannot contain child nodes"),
        ));
    }

    let mut kind: Option<FieldType> = None;
    let mut seen_kind = false;
    let mut format: Option<String> = None;
    let mut seen_format = false;
    let mut required: Option<bool> = None;
    let mut seen_required = false;
    let mut many: Option<bool> = None;
    let mut seen_many = false;
    let mut acyclic: Option<bool> = None;
    let mut seen_acyclic = false;
    let mut values: Vec<String> = Vec::new();
    let mut targets: Vec<(String, Span)> = Vec::new();
    let mut roles: Vec<String> = Vec::new();
    let owner_label = format!("field '{owner}.{field_name}'");

    for field in &node.fields {
        match field.key.as_str() {
            "kind" => {
                if seen_kind {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Field '{owner}.{field_name}' declares 'kind' more than once"),
                    ));
                    continue;
                }
                seen_kind = true;
                let parsed = match scalar_field_text(field) {
                    Some("string") => Some(FieldType::String),
                    Some("prose") => Some(FieldType::Prose),
                    Some("scalar") => Some(FieldType::Scalar),
                    Some("enum") => Some(FieldType::Enum),
                    Some("date") => Some(FieldType::Date),
                    Some("number") => Some(FieldType::Number),
                    Some("bool") => Some(FieldType::Bool),
                    Some("asset") => Some(FieldType::Asset),
                    Some("ref") => Some(FieldType::Ref),
                    Some("external") => Some(FieldType::External),
                    _ => None,
                };
                match parsed {
                    Some(value) => kind = Some(value),
                    None => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!(
                            "Field '{owner}.{field_name}' has unknown kind '{}'",
                            field.value.as_display()
                        ),
                    )),
                }
            }
            "format" => {
                if seen_format {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Field '{owner}.{field_name}' declares 'format' more than once"),
                    ));
                    continue;
                }
                seen_format = true;
                match scalar_field_text(field) {
                    Some(name) if prose::is_registered(name) => format = Some(name.to_string()),
                    _ => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!(
                            "Field '{owner}.{field_name}' has unknown format '{}' (expected one of: {})",
                            field.value.as_display(),
                            prose::formats().collect::<Vec<_>>().join(", ")
                        ),
                    )),
                }
            }
            "required" => {
                if seen_required {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Field '{owner}.{field_name}' declares 'required' more than once"),
                    ));
                } else {
                    seen_required = true;
                    required =
                        parse_meta_bool(path, source, field, &owner_label, dialect, diagnostics);
                }
            }
            "many" => {
                if seen_many {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Field '{owner}.{field_name}' declares 'many' more than once"),
                    ));
                } else {
                    seen_many = true;
                    many = parse_meta_bool(path, source, field, &owner_label, dialect, diagnostics);
                }
            }
            "acyclic" => {
                if seen_acyclic {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!("Field '{owner}.{field_name}' declares 'acyclic' more than once"),
                    ));
                } else {
                    seen_acyclic = true;
                    acyclic =
                        parse_meta_bool(path, source, field, &owner_label, dialect, diagnostics);
                }
            }
            "values" | "role" => {
                let (slot, writable, grammar): (_, fn(&str) -> bool, _) = if field.key == "values" {
                    (&mut values, is_bare_value, "[A-Za-z0-9_.+-]+ segments joined by '::'")
                } else {
                    (&mut roles, is_instance_id, "[A-Za-z0-9_.-]+ that does not start with '_' or end with '.'")
                };
                match scalar_field_text(field) {
                    // A document could never write any other.
                    Some(value) if !value.is_empty() && !writable(value) => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!(
                            "Attribute '{}' in field '{owner}.{field_name}' cannot be '{value}': documents write it as one word, {grammar}",
                            field.key
                        ),
                    )),
                    Some(value) if !value.is_empty() => slot.push(value.to_string()),
                    Some(_) => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!(
                            "Attribute '{}' in field '{owner}.{field_name}' cannot be empty",
                            field.key
                        ),
                    )),
                    None => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        format!(
                            "Attribute '{}' in field '{owner}.{field_name}' must be a scalar or string",
                            field.key
                        ),
                    )),
                }
            }
            "target" => {
                if let Some(reference) =
                    name_ref(path, source, field, &owner_label, dialect, diagnostics)
                {
                    targets.push(reference);
                }
            }
            other => diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!("Unknown attribute '{other}' in field '{owner}.{field_name}'"),
            )),
        }
    }

    if !seen_kind {
        diagnostics.push(profile_error(
            path,
            source,
            node.header_span,
            dialect.invalid_code,
            format!("Field '{owner}.{field_name}' is missing required attribute 'kind'"),
        ));
    }

    if let Some(kind) = kind {
        if kind == FieldType::Enum {
            if values.is_empty() {
                diagnostics.push(profile_error(
                    path,
                    source,
                    node.header_span,
                    dialect.invalid_code,
                    format!("Enum field '{owner}.{field_name}' must declare at least one 'values'"),
                ));
            }
        } else if !values.is_empty() {
            diagnostics.push(profile_error(
                path,
                source,
                node.header_span,
                dialect.invalid_code,
                format!("Field '{owner}.{field_name}' declares 'values' but is not of kind enum"),
            ));
        }
        if kind == FieldType::Prose {
            format.get_or_insert_with(|| prose::DEFAULT_FORMAT.to_string());
        } else if seen_format {
            diagnostics.push(profile_error(
                path,
                source,
                node.header_span,
                dialect.invalid_code,
                format!("Field '{owner}.{field_name}' declares 'format' but is not of kind prose"),
            ));
        }
        if kind != FieldType::Ref {
            if !targets.is_empty() {
                diagnostics.push(profile_error(
                    path,
                    source,
                    node.header_span,
                    dialect.invalid_code,
                    format!(
                        "Field '{owner}.{field_name}' declares 'target' but is not of kind ref"
                    ),
                ));
            }
            if !roles.is_empty() {
                diagnostics.push(profile_error(
                    path,
                    source,
                    node.header_span,
                    dialect.invalid_code,
                    format!("Field '{owner}.{field_name}' declares 'role' but is not of kind ref"),
                ));
            }
            if acyclic == Some(true) {
                diagnostics.push(profile_error(
                    path,
                    source,
                    node.header_span,
                    dialect.invalid_code,
                    format!(
                        "Field '{owner}.{field_name}' declares 'acyclic' but is not of kind ref"
                    ),
                ));
            }
        }
    }

    if diagnostics.len() > start_errors || kind.is_none() {
        return None;
    }

    Some(RawFieldDef {
        field_type: kind?,
        format,
        required: required.unwrap_or(false),
        many: many.unwrap_or(false),
        values,
        targets,
        roles,
        acyclic: acyclic.unwrap_or(false),
        span: node.header_span,
    })
}

fn parse_check(
    path: &str,
    source: &str,
    owner: &str,
    node: &Node,
    dialect: Dialect,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<RawCheckDef> {
    let start_errors = diagnostics.len();
    let label = format!("check '{owner}.{}'", node.id);
    let invalid = |span: Span, message: String| profile_error(path, source, span, dialect.invalid_code, message);
    if let Some(child) = node.children.first() {
        diagnostics.push(invalid(child.header_span, format!("The {label} cannot contain child nodes")));
    }

    let strategy = node
        .fields
        .iter()
        .find(|field| field.key == "strategy")
        .and_then(|field| match &field.value {
            Value::Bare { value } if is_strategy_name(value) => Some(value.clone()),
            _ => None,
        });
    let Some(strategy) = strategy else {
        diagnostics.push(invalid(
            node.header_span,
            format!("The {label} needs 'strategy': field, child, incoming or one of {CONFIG_FILE}"),
        ));
        return None;
    };
    let kind = CheckKind::of(&strategy);
    let mut check = CheckDef {
        kind,
        strategy,
        field: None,
        child: None,
        from: Vec::new(),
        optional: false,
        when_field: None,
        when_value: Vec::new(),
        severity: Severity::Error,
        message: None,
        origin: owner.to_string(),
    };
    let mut child = None;
    let mut from = Vec::new();
    let mut seen = BTreeSet::new();
    for field in &node.fields {
        let key = field.key.as_str();
        let belongs = match key {
            "strategy" | "when_field" | "when_value" | "severity" | "message" => true,
            "field" => matches!(kind, CheckKind::Field | CheckKind::Incoming),
            "child" => kind == CheckKind::Child,
            "from" => kind == CheckKind::Incoming,
            "optional" => kind == CheckKind::Test,
            _ => false,
        };
        if !belongs {
            diagnostics.push(invalid(
                field.span,
                format!("The {label} has '{key}', which its strategy '{}' does not use", check.strategy),
            ));
            continue;
        }
        if !matches!(key, "when_value" | "from") && !seen.insert(key) {
            diagnostics.push(invalid(field.span, format!("The {label} declares '{key}' more than once")));
            continue;
        }
        let text = scalar_field_text(field).filter(|text| !text.trim().is_empty()).map(str::to_string);
        match key {
            "strategy" => {}
            "child" => child = name_ref(path, source, field, &label, dialect, diagnostics),
            "from" => from.extend(name_ref(path, source, field, &label, dialect, diagnostics)),
            "optional" => {
                check.optional =
                    parse_meta_bool(path, source, field, &label, dialect, diagnostics).unwrap_or(false);
            }
            "severity" => match text.as_deref() {
                Some("error") => check.severity = Severity::Error,
                Some("warning") => check.severity = Severity::Warning,
                _ => diagnostics.push(invalid(field.span, format!("The severity of the {label} must be error or warning"))),
            },
            _ if text.is_none() => {
                diagnostics.push(invalid(field.span, format!("'{key}' in the {label} must be a text that is not empty")));
            }
            "field" => check.field = text,
            "when_field" => check.when_field = text,
            "when_value" => check.when_value.extend(text),
            _ => check.message = text,
        }
    }
    let missing = match kind {
        CheckKind::Field if check.field.is_none() => Some("field"),
        CheckKind::Child if child.is_none() => Some("child"),
        _ if !check.when_value.is_empty() && check.when_field.is_none() => Some("when_field"),
        _ => None,
    };
    if let Some(key) = missing.filter(|_| diagnostics.len() == start_errors) {
        diagnostics.push(invalid(node.header_span, format!("The {label} needs '{key}'")));
    }
    (diagnostics.len() == start_errors).then_some(RawCheckDef { check, child, from, span: node.header_span })
}

/// Names known to the engine before composition.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub types: BTreeSet<String>,
    pub namespaces: BTreeSet<String>,
    pub local_owners: BTreeMap<String, String>,
    pub std_types: BTreeSet<String>,
}

impl Registry {
    pub fn add_type(&mut self, name: &str, owner: Option<&str>, is_stdlib: bool) {
        self.types.insert(name.to_string());
        if is_stdlib {
            self.std_types.insert(name.to_string());
        }
        if let Some(owner) = owner {
            self.local_owners
                .insert(name.to_string(), owner.to_string());
        }
        let segments: Vec<&str> = name.split("::").collect();
        for index in 1..segments.len() {
            self.namespaces.insert(segments[..index].join("::"));
        }
    }

    pub fn is_local(&self, name: &str) -> bool {
        self.local_owners.contains_key(name)
    }

    pub fn covers(&self, path: &str) -> bool {
        self.types.contains(path) || self.namespaces.contains(path)
    }
}

pub fn build_registry(types: &[RawTypeDef]) -> Registry {
    let mut registry = Registry::default();
    for def in types {
        registry.add_type(&def.name, def.owner.as_deref(), def.is_stdlib);
    }
    registry
}

/// File-local import resolution table.
#[derive(Clone, Debug, Default)]
pub struct FileImports {
    pub local: BTreeMap<String, String>,
    pub covered_types: BTreeSet<String>,
    pub covered_namespaces: BTreeSet<String>,
}

impl FileImports {
    pub fn covers(&self, canonical: &str) -> bool {
        if self.covered_types.contains(canonical) {
            return true;
        }
        self.covered_namespaces
            .iter()
            .any(|namespace| canonical.starts_with(&format!("{namespace}::")))
    }

    /// The name that means `canonical` in this file: its own, unless here it is
    /// that of another type, and then the one that the file gives it, if any.
    pub fn written_name<'a>(&'a self, canonical: &'a str) -> Option<&'a str> {
        // Names with `::` are never looked up among the local ones.
        if canonical.contains("::") || self.local.get(canonical).is_none_or(|named| named == canonical) {
            return Some(canonical);
        }
        self.local.iter().find(|(_, named)| *named == canonical).map(|(name, _)| name.as_str())
    }
}

fn short_name(canonical: &str) -> &str {
    canonical.rsplit("::").next().unwrap_or(canonical)
}

/// Validate and resolve the `use` lines of one file.
pub fn build_file_imports(
    path: &str,
    source: &str,
    imports: &[Import],
    registry: &Registry,
    _dialect: Dialect,
) -> Result<FileImports, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut table = FileImports::default();
    let mut entries: Vec<(String, String, bool)> = Vec::new();

    for import in imports {
        if registry.types.contains(&import.path) {
            let local = match &import.alias {
                Some(alias) => alias.clone(),
                None => short_name(&import.path).to_string(),
            };
            let is_alias = import.alias.is_some();
            table.covered_types.insert(import.path.clone());
            entries.push((local, import.path.clone(), is_alias));
        } else if registry.namespaces.contains(&import.path) {
            if import.alias.is_some() {
                diagnostics.push(profile_error(
                    path,
                    source,
                    import.span,
                    "E-IMPORT-UNKNOWN",
                    format!(
                        "import '{}' is a namespace and cannot be aliased with 'as'",
                        import.path
                    ),
                ));
                continue;
            }
            table.covered_namespaces.insert(import.path.clone());
            let prefix = format!("{}::", import.path);
            for name in &registry.types {
                if let Some(rest) = name.strip_prefix(&prefix) {
                    if !rest.contains("::") {
                        entries.push((short_name(name).to_string(), name.clone(), false));
                    }
                }
            }
        } else {
            diagnostics.push(profile_error(
                path,
                source,
                import.span,
                "E-IMPORT-UNKNOWN",
                format!(
                    "import '{}' does not name a known type or namespace",
                    import.path
                ),
            ));
        }
    }

    for (local, canonical, is_alias) in entries {
        if let Some(existing) = table.local.get(&local) {
            if *existing == canonical {
                continue;
            }
            let both_aliases = is_alias
                && imports
                    .iter()
                    .any(|import| import.alias.as_deref() == Some(local.as_str()));
            let code = if both_aliases {
                "E-IMPORT-ALIAS-CONFLICT"
            } else {
                "E-IMPORT-AMBIGUOUS"
            };
            let span = imports
                .iter()
                .find(|import| {
                    import.alias.as_deref() == Some(local.as_str())
                        || short_name(&import.path) == local
                })
                .map(|import| import.span)
                .unwrap_or(Span::new(0, 0));
            diagnostics.push(profile_error(
                path,
                source,
                span,
                code,
                format!(
                    "local name '{local}' is ambiguous: it resolves to both '{existing}' and '{canonical}'"
                ),
            ));
            continue;
        }
        table.local.insert(local, canonical);
    }

    if diagnostics.is_empty() {
        Ok(table)
    } else {
        Err(diagnostics)
    }
}

/// Outcome of resolving a written type name inside one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    Unknown,
    ImportRequired,
    LocalOutside { owner: String },
}

/// Resolve a written type name to its canonical form (document context).
///
/// Local types resolve to their canonical name; scoping (a local type may only
/// appear under an instance of its owner) is enforced separately.
pub fn resolve_type_name(
    raw: &str,
    imports: &FileImports,
    registry: &Registry,
    user_file: bool,
) -> Result<String, ResolveError> {
    let canonical = if raw.contains("::") {
        if !registry.types.contains(raw) {
            return Err(ResolveError::Unknown);
        }
        raw.to_string()
    } else if let Some(canonical) = imports.local.get(raw) {
        canonical.clone()
    } else if registry.types.contains(raw) {
        raw.to_string()
    } else {
        return Err(ResolveError::Unknown);
    };

    if user_file && registry.std_types.contains(&canonical) && !imports.covers(&canonical) {
        return Err(ResolveError::ImportRequired);
    }

    Ok(canonical)
}

/// Same as [`resolve_type_name`] but scoped to a definition context.
pub fn resolve_type_name_in_context(
    raw: &str,
    imports: &FileImports,
    registry: &Registry,
    user_file: bool,
    context: Option<&str>,
) -> Result<String, ResolveError> {
    let canonical = if raw.contains("::") {
        if !registry.types.contains(raw) {
            return Err(ResolveError::Unknown);
        }
        raw.to_string()
    } else if let Some(canonical) = imports.local.get(raw) {
        canonical.clone()
    } else if registry.types.contains(raw) {
        raw.to_string()
    } else {
        return Err(ResolveError::Unknown);
    };

    if user_file && registry.std_types.contains(&canonical) && !imports.covers(&canonical) {
        return Err(ResolveError::ImportRequired);
    }

    if let Some(owner) = registry.local_owners.get(&canonical) {
        let allowed = match context {
            Some(context) => {
                context == owner.as_str() || context.starts_with(&format!("{owner}::"))
            }
            None => false,
        };
        if !allowed {
            return Err(ResolveError::LocalOutside {
                owner: owner.clone(),
            });
        }
    }

    Ok(canonical)
}

#[derive(Clone, Debug)]
struct ResolvedType {
    name: String,
    owner: Option<String>,
    file: String,
    is_stdlib: bool,
    header_span: Span,
    label: Option<String>,
    components: Vec<String>,
    children: Vec<String>,
    fields: BTreeMap<String, FieldDef>,
    checks: BTreeMap<String, CheckDef>,
    local_types: Vec<String>,
}

/// Assemble the final profile from raw declarations.
pub fn assemble_profile(
    config: ProjectConfig,
    raw_types: Vec<RawTypeDef>,
    imports_by_file: &BTreeMap<String, FileImports>,
    sources: &BTreeMap<String, String>,
    registry: &Registry,
) -> Result<Profile, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();

    // Duplicate declarations.
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for def in &raw_types {
        if let Some(previous) = seen.get(&def.name) {
            let source = sources.get(&def.file).cloned().unwrap_or_default();
            diagnostics.push(profile_error(
                &def.file,
                &source,
                def.header_span,
                "E-PROFILE-INVALID",
                format!(
                    "Duplicate type '{}' (already declared in {})",
                    def.name, previous
                ),
            ));
        } else {
            seen.insert(def.name.clone(), def.file.clone());
        }
    }

    let mut resolved: BTreeMap<String, ResolvedType> = BTreeMap::new();
    for def in &raw_types {
        let source = sources.get(&def.file).cloned().unwrap_or_default();
        let empty = FileImports::default();
        let imports = imports_by_file.get(&def.file).unwrap_or(&empty);
        let user_file = !def.is_stdlib;
        let mut errors = Vec::new();

        let mut resolve = |raw: &str, span: Span, context: Option<&str>| -> Option<String> {
            match resolve_type_name_in_context(raw, imports, registry, user_file, context) {
                Ok(name) => Some(name),
                Err(ResolveError::Unknown) => {
                    errors.push(profile_error(
                        &def.file,
                        &source,
                        span,
                        "E-PROFILE-INVALID",
                        format!("Type '{raw}' referenced by '{}' does not exist", def.name),
                    ));
                    None
                }
                Err(ResolveError::ImportRequired) => {
                    errors.push(profile_error(
                        &def.file,
                        &source,
                        span,
                        "E-IMPORT-REQUIRED",
                        format!(
                            "Type '{raw}' belongs to the standard library and requires a 'use' import in {}",
                            def.file
                        ),
                    ));
                    None
                }
                Err(ResolveError::LocalOutside { owner }) => {
                    errors.push(profile_error(
                        &def.file,
                        &source,
                        span,
                        "E-LOCAL-TYPE-OUTSIDE",
                        format!(
                            "Local type '{raw}' is private to '{owner}' and cannot be referenced from '{}'",
                            def.name
                        ),
                    ));
                    None
                }
            }
        };

        let components: Vec<String> = def
            .components
            .iter()
            .filter_map(|(raw, span)| resolve(raw, *span, Some(&def.name)))
            .collect();
        let children: Vec<String> = def
            .children
            .iter()
            .filter_map(|(raw, span)| {
                if raw == "*" {
                    return Some(raw.clone());
                }
                resolve(raw, *span, Some(&def.name))
            })
            .collect();

        let mut fields = BTreeMap::new();
        for (field_name, field) in &def.fields {
            let mut targets = Vec::new();
            for (raw, span) in &field.targets {
                if raw == "*" {
                    targets.push(raw.clone());
                    continue;
                }
                if let Some(name) = resolve(raw, *span, Some(&def.name)) {
                    targets.push(name);
                }
            }
            fields.insert(
                field_name.clone(),
                FieldDef {
                    field_type: field.field_type,
                    format: field.format.clone(),
                    required: field.required,
                    many: field.many,
                    values: field.values.clone(),
                    targets,
                    roles: field.roles.clone(),
                    acyclic: field.acyclic,
                    origin: def.name.clone(),
                    position: field.span.start,
                },
            );
        }

        let mut checks = BTreeMap::new();
        for (check_name, raw) in &def.checks {
            let mut check = raw.check.clone();
            let mut named = |(raw, span): &(String, Span)| match raw.as_str() {
                "*" => Some(raw.clone()),
                _ => resolve(raw, *span, Some(&def.name)),
            };
            check.child = raw.child.as_ref().and_then(&mut named);
            check.from = raw.from.iter().filter_map(&mut named).collect();
            checks.insert(check_name.clone(), check);
        }
        for (check_name, raw) in &def.checks {
            let strategy = &raw.check.strategy;
            if raw.check.kind == CheckKind::Test && !config.tests.contains_key(strategy) {
                errors.push(profile_error(
                    &def.file,
                    &source,
                    raw.span,
                    "E-PROFILE-INVALID",
                    format!("The check '{}.{check_name}' uses the strategy '{strategy}', which {CONFIG_FILE} does not declare as [tests.{strategy}]", def.name),
                ));
            }
        }

        let had_errors = !errors.is_empty();
        diagnostics.append(&mut errors);
        if had_errors {
            continue;
        }

        resolved.insert(
            def.name.clone(),
            ResolvedType {
                name: def.name.clone(),
                owner: def.owner.clone(),
                file: def.file.clone(),
                is_stdlib: def.is_stdlib,
                header_span: def.header_span,
                label: def.label.clone(),
                components,
                children,
                fields,
                checks,
                local_types: def.local_types.clone(),
            },
        );
    }

    // Composition.
    let mut composed: BTreeMap<String, TypeDef> = BTreeMap::new();
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let names: Vec<String> = resolved.keys().cloned().collect();
    for name in &names {
        compose_type(
            name,
            &resolved,
            &mut state,
            &mut stack,
            &mut composed,
            &mut diagnostics,
            sources,
        );
    }

    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let profile = Profile {
        project: config.name,
        ack_limit: config.ack_limit,
        start: config.start,
        types: composed,
    };
    validate_profile(&profile)?;
    Ok(profile)
}

fn compose_type(
    name: &str,
    resolved: &BTreeMap<String, ResolvedType>,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    out: &mut BTreeMap<String, TypeDef>,
    diagnostics: &mut Vec<Diagnostic>,
    sources: &BTreeMap<String, String>,
) {
    match state.get(name).copied().unwrap_or(0) {
        2 => return,
        1 => return,
        _ => {}
    }
    let Some(def) = resolved.get(name) else {
        return;
    };
    state.insert(name.to_string(), 1);
    stack.push(name.to_string());

    let source = sources.get(&def.file).cloned().unwrap_or_default();

    // Duplicate components.
    let mut seen_components: BTreeSet<&str> = BTreeSet::new();
    for component in &def.components {
        if component == name {
            let start = stack.iter().position(|entry| entry == name).unwrap_or(0);
            let mut chain: Vec<String> = stack[start..].to_vec();
            chain.push(name.to_string());
            diagnostics.push(profile_error(
                &def.file,
                &source,
                def.header_span,
                "E-TYPE-COMPOSE-CYCLE",
                format!("Composition cycle: {}", chain.join(" -> ")),
            ));
            continue;
        }
        if !seen_components.insert(component.as_str()) {
            diagnostics.push(profile_error(
                &def.file,
                &source,
                def.header_span,
                "E-TYPE-COMPOSE-DUPLICATE",
                format!("Type '{name}' declares component '{component}' more than once"),
            ));
        }
    }

    let mut components = def.components.clone();
    components.sort();
    components.dedup();

    let mut fields: BTreeMap<String, FieldDef> = BTreeMap::new();
    let mut children: BTreeSet<String> = BTreeSet::new();
    let mut checks: BTreeMap<String, CheckDef> = BTreeMap::new();
    let mut failed = false;

    for component in &components {
        if stack.iter().any(|entry| entry == component) {
            let start = stack
                .iter()
                .position(|entry| entry == component)
                .unwrap_or(0);
            let mut chain: Vec<String> = stack[start..].to_vec();
            chain.push(component.clone());
            diagnostics.push(profile_error(
                &def.file,
                &source,
                def.header_span,
                "E-TYPE-COMPOSE-CYCLE",
                format!("Composition cycle: {}", chain.join(" -> ")),
            ));
            failed = true;
            continue;
        }
        if !resolved.contains_key(component) {
            continue;
        }
        compose_type(component, resolved, state, stack, out, diagnostics, sources);
        let Some(component_def) = out.get(component) else {
            failed = true;
            continue;
        };
        for (check_name, check) in &component_def.checks {
            let known = checks.entry(check_name.clone()).or_insert_with(|| check.clone());
            if known.origin != check.origin {
                diagnostics.push(check_collision(def, &source, check_name, &known.origin, &check.origin));
                failed = true;
            }
        }
        for (field_name, field) in &component_def.fields {
            match fields.get(field_name) {
                Some(existing) if existing.origin != field.origin => {
                    diagnostics.push(profile_error(
                        &def.file,
                        &source,
                        def.header_span,
                        "E-TYPE-COMPOSE-COLLISION",
                        format!(
                            "Field '{field_name}' of composed type '{name}' is declared by both '{}' and '{}'",
                            existing.origin, field.origin
                        ),
                    ));
                    failed = true;
                }
                Some(_) => {}
                None => {
                    fields.insert(field_name.clone(), field.clone());
                }
            }
        }
        for child in &component_def.children {
            // Local types are private to their owner and never leak through
            // composition.
            let is_local = out
                .get(child)
                .map(|type_def| type_def.owner.is_some())
                .unwrap_or(false);
            if !is_local {
                children.insert(child.clone());
            }
        }
    }

    for (field_name, field) in &def.fields {
        match fields.get(field_name) {
            Some(existing) if existing.origin != def.name => {
                diagnostics.push(profile_error(
                    &def.file,
                    &source,
                    def.header_span,
                    "E-TYPE-COMPOSE-COLLISION",
                    format!(
                        "Field '{field_name}' of composed type '{name}' is declared by both '{}' and '{}'",
                        existing.origin, def.name
                    ),
                ));
                failed = true;
            }
            _ => {
                fields.insert(field_name.clone(), field.clone());
            }
        }
    }

    for (check_name, check) in &def.checks {
        if let Some(inherited) = checks.insert(check_name.clone(), check.clone()) {
            diagnostics.push(check_collision(def, &source, check_name, &inherited.origin, name));
            failed = true;
        }
    }
    let tests: BTreeSet<String> = checks
        .values()
        .filter(|check| check.kind == CheckKind::Test)
        .map(|check| check.strategy.clone())
        .collect();

    // A child of its own replaces the inherited one that it is composed from:
    // otherwise the original would still be a way around the own checks.
    let own: BTreeSet<&String> = def.children.iter().chain(&def.local_types).collect();
    children.retain(|inherited| !own.iter().any(|child| is_composed_from(child, inherited, resolved)));
    children.extend(own.into_iter().cloned());

    stack.pop();
    state.insert(name.to_string(), 2);

    if failed {
        return;
    }

    let mut order: Vec<(usize, usize, String)> = Vec::new();
    for (field_name, field) in &fields {
        // In canonical order, so that formatting the type does not move them.
        let from = components.iter().enumerate().find_map(|(index, component)| {
            let inherited = out.get(component)?.fields.get(field_name)?;
            Some((index, inherited.position))
        });
        let (group, position) = from.unwrap_or((components.len(), field.position));
        order.push((group, position, field_name.clone()));
    }
    order.sort();
    for (position, (_, _, field_name)) in order.into_iter().enumerate() {
        if let Some(field) = fields.get_mut(&field_name) {
            field.position = position;
        }
    }

    out.insert(
        name.to_string(),
        TypeDef {
            label: def.label.clone(),
            components,
            fields,
            children: children.into_iter().collect(),
            checks,
            tests: tests.into_iter().collect(),
            local_types: def.local_types.clone(),
            owner: def.owner.clone(),
            file: (!def.is_stdlib).then(|| def.file.clone()),
            span: def.header_span,
        },
    );
}

/// Whether `name` has `base` among its components, at any depth. It works before
/// the types are assembled, so it cannot assume that there are no cycles.
fn is_composed_from(name: &str, base: &str, resolved: &BTreeMap<String, ResolvedType>) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut pending = vec![name];
    while let Some(def) = pending.pop().and_then(|name| resolved.get(name)) {
        for component in &def.components {
            if component == base {
                return true;
            }
            if seen.insert(component) {
                pending.push(component);
            }
        }
    }
    false
}

fn check_collision(def: &ResolvedType, source: &str, check: &str, one: &str, other: &str) -> Diagnostic {
    profile_error(
        &def.file,
        source,
        def.header_span,
        "E-TYPE-COMPOSE-COLLISION",
        format!("Check '{check}' of composed type '{}' is declared by both '{one}' and '{other}'", def.name),
    )
}

fn invalid_profile(diagnostics: &mut Vec<Diagnostic>, message: String) {
    diagnostics.push(Diagnostic::error("E-PROFILE-INVALID", message, CONFIG_FILE));
}

/// Why a check could never work as written: nobody would notice, because it
/// would always fail or never apply. A type can answer for others that it is
/// composed from, so what counts is whether some type of the profile would do.
fn check_problems(profile: &Profile, type_name: &str, def: &TypeDef, check: &CheckDef) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(name) = &check.when_field {
        match def.fields.get(name) {
            None => out.push(format!("has the when_field '{name}', which its type does not have")),
            Some(field) => {
                let impossible = check.when_value.iter().filter(|value| !can_be_written(field, value));
                out.extend(impossible.map(|value| format!("waits for {name} '{value}', which is not one of its values")));
            }
        }
    }
    match (check.kind, &check.field) {
        (CheckKind::Field, Some(name)) if !def.fields.contains_key(name) => {
            out.push(format!("asks for the field '{name}', which its type does not have"));
        }
        (CheckKind::Incoming, Some(name)) => {
            let is_ref = |def: &TypeDef| def.fields.get(name).is_some_and(|field| field.field_type == FieldType::Ref);
            let possible = |from: &str| profile.types.iter().any(|(kind, def)| profile.accepts(from, kind) && is_ref(def));
            if (check.from.is_empty() || check.from.iter().any(|from| from == "*")) && !possible("*") {
                out.push(format!("counts references in '{name}', which is not a reference of any type"));
            }
            for from in check.from.iter().filter(|from| *from != "*" && !possible(from)) {
                out.push(format!("counts references in '{name}', which is not a reference of '{from}'"));
            }
        }
        _ => {}
    }
    if let Some(child) = &check.child {
        let allowed = |kind: &str| def.children.iter().any(|allowed| profile.accepts(allowed, kind));
        // A local type is only for what is inside its owner.
        let reaches = |def: &TypeDef| def.owner.as_ref().is_none_or(|owner| can_be_inside(profile, type_name, owner));
        if !profile.types.iter().any(|(kind, def)| profile.accepts(child, kind) && allowed(kind) && reaches(def)) {
            out.push(format!("asks for a child '{child}', which its type does not accept"));
        }
    }
    out
}

/// Whether a document could give a field this value, as text.
fn can_be_written(field: &FieldDef, value: &str) -> bool {
    match field.field_type {
        FieldType::Enum => field.values.iter().any(|known| known == value),
        FieldType::Bool => matches!(value, "true" | "false"),
        FieldType::Number => is_bare_value(value) && value.parse::<f64>().is_ok_and(f64::is_finite),
        FieldType::Date => value.parse::<jiff::civil::Date>().is_ok_and(|date| date.to_string() == value),
        FieldType::Scalar => is_bare_value(value),
        FieldType::Ref => is_instance_id(value),
        FieldType::String | FieldType::Prose | FieldType::Asset | FieldType::External => true,
    }
}

/// Whether a document of the type `name` can be of the type `owner` or be
/// somewhere below one.
fn can_be_inside(profile: &Profile, name: &str, owner: &str) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::from([owner]);
    let mut pending = vec![owner];
    while let Some(def) = pending.pop().and_then(|kind| profile.types.get(kind)) {
        for kind in profile.types.keys() {
            if !seen.contains(kind.as_str()) && def.children.iter().any(|allowed| profile.accepts(allowed, kind)) {
                seen.insert(kind);
                pending.push(kind);
            }
        }
    }
    seen.contains(name)
}

/// Validate cross-references and internal coherence of the assembled profile.
pub fn validate_profile(profile: &Profile) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let types = &profile.types;

    for (type_name, type_def) in types {
        for (field_name, def) in &type_def.fields {
            if def.field_type == FieldType::Enum && def.values.is_empty() {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "Field '{type_name}.{field_name}' is of type enum but declares no values in 'values'"
                    ),
                );
            }
            if def.field_type != FieldType::Ref {
                if !def.targets.is_empty() {
                    invalid_profile(
                        &mut diagnostics,
                        format!(
                            "Field '{type_name}.{field_name}' declares 'target' but is not of type ref"
                        ),
                    );
                }
                if !def.roles.is_empty() {
                    invalid_profile(
                        &mut diagnostics,
                        format!(
                            "Field '{type_name}.{field_name}' declares 'role' but is not of type ref"
                        ),
                    );
                }
            } else {
                for target in &def.targets {
                    if target != "*" && !types.contains_key(target) {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "Field '{type_name}.{field_name}' references target type '{target}' that does not exist in types"
                            ),
                        );
                    }
                }
            }
        }
        for child in &type_def.children {
            if child != "*" && !types.contains_key(child) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "Type '{type_name}' declares child type '{child}' that does not exist in types"
                    ),
                );
            }
        }
        for component in &type_def.components {
            if !types.contains_key(component) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "Type '{type_name}' declares component '{component}' that does not exist in types"
                    ),
                );
            }
        }
    }

    for (type_name, def) in types {
        for (check_name, check) in &def.checks {
            // A type can inherit a check without what it needs. What is already
            // wrong where it is declared is said only there.
            let declared = types.get(&check.origin).filter(|_| check.origin != *type_name);
            if declared.is_some_and(|origin| !check_problems(profile, &check.origin, origin, check).is_empty()) {
                continue;
            }
            for reason in check_problems(profile, type_name, def, check) {
                invalid_profile(&mut diagnostics, format!("The check '{type_name}.{check_name}' {reason}"));
            }
        }
    }

    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Embedded standard-library declarations grouped by domain. No file of a
/// project can have these names, which do not end in `.dall`.
const STDLIB_TYPE_FILES: &[(&str, &str)] = &[
    ("_std::contracts", include_str!("stdlib/contracts.dall")),
    ("_std::modeling", include_str!("stdlib/modeling.dall")),
    ("_std::processes", include_str!("stdlib/processes.dall")),
    (
        "_std::requirements",
        include_str!("stdlib/requirements.dall"),
    ),
];

/// Parse the embedded standard library into raw declarations.
pub fn load_stdlib_definitions() -> Result<Vec<RawTypeDef>, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut types = Vec::new();

    for (path, source) in STDLIB_TYPE_FILES.iter().copied() {
        let parsed = match parse_file_str(path, source) {
            Ok(parsed) => parsed,
            Err(mut errors) => {
                for error in &mut errors {
                    if error.code == "E-SYNTAX" {
                        error.code = STDLIB_DIALECT.parse_code.to_string();
                    }
                }
                diagnostics.append(&mut errors);
                continue;
            }
        };
        let file = DefinitionFile {
            path: path.to_string(),
            source: source.to_string(),
            parsed,
            dialect: STDLIB_DIALECT,
        };
        match parse_definition_file(&file) {
            Ok(mut file_types) => types.append(&mut file_types),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    if diagnostics.is_empty() {
        Ok(types)
    } else {
        Err(diagnostics)
    }
}

/// Parse every embedded standard-library file as a [`DefinitionFile`].
pub fn stdlib_definition_files() -> Vec<DefinitionFile> {
    let mut files = Vec::new();
    for (path, source) in STDLIB_TYPE_FILES.iter().copied() {
        if let Ok(parsed) = parse_file_str(path, source) {
            files.push(DefinitionFile {
                path: path.to_string(),
                source: source.to_string(),
                parsed,
                dialect: STDLIB_DIALECT,
            });
        }
    }
    files
}

/// Build a profile from in-memory definition sources.
///
/// Each entry is `(path, source)`; the path is only used for diagnostics and
/// to key file-local imports. Used by tests and tooling.
pub fn build_profile_from_sources(
    config: ProjectConfig,
    files: &[(&str, &str)],
    include_stdlib: bool,
) -> Result<Profile, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut definition_files = Vec::new();

    for (path, source) in files {
        let parsed = match parse_file_str(path, source) {
            Ok(parsed) => parsed,
            Err(mut errors) => {
                for error in &mut errors {
                    if error.code == "E-SYNTAX" {
                        error.code = USER_DIALECT.parse_code.to_string();
                    }
                }
                diagnostics.append(&mut errors);
                continue;
            }
        };
        sources.insert((*path).to_string(), (*source).to_string());
        definition_files.push(DefinitionFile {
            path: (*path).to_string(),
            source: (*source).to_string(),
            parsed,
            dialect: USER_DIALECT,
        });
    }

    let mut raw_types = if include_stdlib {
        for file in stdlib_definition_files() {
            sources.insert(file.path.clone(), file.source.clone());
        }
        match load_stdlib_definitions() {
            Ok(value) => value,
            Err(mut errors) => {
                diagnostics.append(&mut errors);
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    for file in &definition_files {
        match parse_definition_file(file) {
            Ok(mut types) => raw_types.append(&mut types),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    let registry = build_registry(&raw_types);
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

    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    assemble_profile(
        config,
        raw_types,
        &imports_by_file,
        &sources,
        &registry,
    )
}
