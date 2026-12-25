//! Declarative project profile (v2) and the embedded standard library.
//!
//! A v2 project has no reserved directory: the engine scans every `.dall` file
//! under the project root and classifies it by its root kind:
//!
//! ```text
//! documentall.toml        # project config: name, ack_limit
//! types/library.dall         # root `_type library::fr { ... }`
//! coverage/rules.dall     # root `_coverage library::coverage::rule { ... }`
//! requirements/FR-07.dall # root `fr FR-07 { ... }` (document)
//! ```
//!
//! Profile definitions (`_type`, `_coverage`) may live in any path. Type names
//! are canonical and global: `fr`, `library::fr`, `_std::docs::fr`. Namespaces only
//! apply to types; instance IDs stay global and unqualified.
//!
//! `_std` is reserved: only the embedded standard library may declare types or
//! coverage rules inside it, and user files must `use` a std type before
//! mentioning it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::domain::evidence::{is_strategy_name, StrategyConfig, StrategyKind, Unlinked};
use crate::domain::identity::RESERVED_TEST;
use crate::domain::model::{
    line_col, Diagnostic, Field, Import, Node, ParsedFile, Severity, Span, Value,
};
use crate::domain::prose;
use crate::domain::syntax::{
    is_canonical_name, parse_file_str, PROFILE_KIND_COVERAGE, PROFILE_KIND_FIELD,
    PROFILE_KIND_TYPE, RESERVED_NAMESPACE,
};

pub const CONFIG_FILE: &str = "documentall.toml";
/// Default maximum number of nodes a single `ack` invocation may acknowledge
/// when `documentall.toml` does not declare `ack_limit` (and `--limit` is not
/// given). Exceeding the effective limit is `E-ACK-LIMIT` and writes nothing.
pub const DEFAULT_ACK_LIMIT: u64 = 30;
pub const STD_NAMESPACE: &str = "_std::docs";
/// Canonical name of the standard-library external source type.
pub const STD_SOURCE_TYPE: &str = "_std::docs::source";
pub const STD_COVERAGE_NAMESPACE: &str = "_std::coverage";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageKind {
    RequiresChild,
    RequiresRef,
    RequiresIncoming,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldDef {
    #[serde(rename = "type")]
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TypeDef {
    pub label: Option<String>,
    /// Canonical component types, lexicographically sorted.
    pub components: Vec<String>,
    pub fields: BTreeMap<String, FieldDef>,
    /// Allowed child types (canonical, sorted, deduplicated). Empty means the
    /// type accepts no children.
    pub children: Vec<String>,
    /// Strategies that the `_test` of its documents can use, sorted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// Canonical names of the local types nested inside this type.
    pub local_types: Vec<String>,
    /// Owning type of a local type (`None` for global types).
    pub owner: Option<String>,
    /// Project file that declares it (`None` for the standard library).
    pub file: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CoverageRule {
    pub name: String,
    pub kind: CoverageKind,
    pub source_type: Option<String>,
    pub target_type: Option<String>,
    pub when_field: Option<String>,
    pub when_value: Option<String>,
    pub child_type: Option<String>,
    pub field: Option<String>,
    pub from_types: Vec<String>,
    pub severity: Severity,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub project: String,
    pub ack_limit: Option<u64>,
    /// Document where reading starts ("where to begin").
    pub start: Option<String>,
    pub types: BTreeMap<String, TypeDef>,
    pub coverage: Vec<CoverageRule>,
}

impl Profile {
    /// Whether `@ID` in a text field is a mention: code has its own `@`, and
    /// reserved fields point to other things.
    pub fn has_mentions(&self, kind: &str, field: &str) -> bool {
        let def = self.types.get(kind).and_then(|def| def.fields.get(field));
        !field.starts_with('_') && def.and_then(|def| def.format.as_deref()) != Some("code")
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
        }
        for rule in self.coverage.iter().filter(|rule| !is_std(&rule.name)) {
            let named = [&rule.source_type, &rule.target_type, &rule.child_type];
            pending.extend(named.into_iter().flatten().map(String::as_str));
            pending.extend(rule.from_types.iter().map(String::as_str));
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
        let applies = |rule: &CoverageRule| {
            let subject = rule.source_type.as_deref().or(rule.target_type.as_deref());
            !is_std(&rule.name) || subject.is_some_and(|kind| used.contains(kind))
        };
        let coverage = self.coverage.iter().filter(|rule| applies(rule)).cloned().collect();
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
            coverage,
        }
    }
}

/// Project configuration parsed from `documentall.toml`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectConfig {
    pub name: String,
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

/// Check `[tests.<name>]`.
fn parse_strategy(name: &str, raw: RawStrategy) -> Result<StrategyConfig, String> {
    if !is_strategy_name(name) {
        return Err("its name must be a lowercase word".to_string());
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
    if raw.timeout == Some(0) {
        return Err("'timeout' must be at least one second".to_string());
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
        Ok(ProjectConfig { name, ack_limit, start, tests })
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

/// Profile nodes (`_type`, `_field`, `_coverage`) never carry `_ack`/`_flag`.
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
    pub header_span: Span,
    pub label: Option<String>,
    pub components: Vec<(String, Span)>,
    pub children: Vec<(String, Span)>,
    pub fields: BTreeMap<String, RawFieldDef>,
    pub tests: Vec<(String, Span)>,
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

#[derive(Clone, Debug)]
pub struct RawCoverageRule {
    pub name: String,
    pub file: String,
    pub header_span: Span,
    pub kind: CoverageKind,
    pub source_type: Option<(String, Span)>,
    pub target_type: Option<(String, Span)>,
    pub when_field: Option<String>,
    pub when_value: Option<String>,
    pub child_type: Option<(String, Span)>,
    pub field: Option<String>,
    pub from_types: Vec<(String, Span)>,
    pub severity: Severity,
    pub message: Option<String>,
}

/// A file whose root node is `_type` or `_coverage`.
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

/// Parse one definition file into raw type/coverage declarations.
pub fn parse_definition_file(
    file: &DefinitionFile,
) -> Result<(Vec<RawTypeDef>, Vec<RawCoverageRule>), Vec<Diagnostic>> {
    let path = file.path.as_str();
    let source = file.source.as_str();
    let dialect = file.dialect;
    let mut diagnostics = Vec::new();
    let mut types = Vec::new();
    let mut coverage = Vec::new();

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
            PROFILE_KIND_COVERAGE => match parse_coverage_node(path, source, root, dialect) {
                Ok(rule) => coverage.push(rule),
                Err(mut errors) => diagnostics.append(&mut errors),
            },
            other => diagnostics.push(profile_error(
                path,
                source,
                root.header_span,
                dialect.invalid_code,
                format!(
                    "Profile definition file must have root '{}' or '{}' nodes, found '{other}'",
                    PROFILE_KIND_TYPE, PROFILE_KIND_COVERAGE
                ),
            )),
        }
    }

    if diagnostics.is_empty() {
        Ok((types, coverage))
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
    let mut children: Vec<(String, Span)> = Vec::new();
    let mut tests: Vec<(String, Span)> = Vec::new();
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
            RESERVED_TEST => match &field.value {
                Value::Bare { value } if is_strategy_name(value) => {
                    tests.push((value.clone(), field.span));
                }
                _ => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    dialect.invalid_code,
                    format!("'_test' in {owner_label} must be the name of a strategy, as in _test: unit"),
                )),
            },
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
                    "Type '{canonical}' may only contain '{PROFILE_KIND_FIELD}' and '{PROFILE_KIND_TYPE}' children, found '{other}'"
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
            header_span: node.header_span,
            label,
            components,
            children,
            fields,
            tests,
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
                let slot = if field.key == "values" {
                    &mut values
                } else {
                    &mut roles
                };
                match scalar_field_text(field) {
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

fn parse_coverage_node(
    path: &str,
    source: &str,
    root: &Node,
    dialect: Dialect,
) -> Result<RawCoverageRule, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let name = root.id.clone();
    if !dialect.is_stdlib && name.starts_with(&format!("{RESERVED_NAMESPACE}::")) {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            "E-RESERVED-NAME",
            format!(
                "Coverage rule '{name}' cannot be declared by a project: the '{RESERVED_NAMESPACE}' namespace is reserved for the standard library"
            ),
        ));
    }
    for child in &root.children {
        diagnostics.push(profile_error(
            path,
            source,
            child.header_span,
            dialect.invalid_code,
            format!(
                "Coverage rule '{name}' cannot contain child nodes (found '{}')",
                child.kind
            ),
        ));
    }

    let mut kind: Option<CoverageKind> = None;
    let mut seen_kind = false;
    let mut source_type: Option<(String, Span)> = None;
    let mut seen_source_type = false;
    let mut target_type: Option<(String, Span)> = None;
    let mut seen_target_type = false;
    let mut when_field: Option<String> = None;
    let mut seen_when_field = false;
    let mut when_value: Option<String> = None;
    let mut seen_when_value = false;
    let mut child_type: Option<(String, Span)> = None;
    let mut seen_child_type = false;
    let mut field: Option<String> = None;
    let mut seen_field = false;
    let mut message: Option<String> = None;
    let mut seen_message = false;
    let mut severity = Severity::Error;
    let mut seen_severity = false;
    let mut from_types: Vec<(String, Span)> = Vec::new();
    let owner = format!("coverage rule '{name}'");

    for field_node in &root.fields {
        match field_node.key.as_str() {
            "kind" => {
                if seen_kind {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!("Coverage rule '{name}' declares 'kind' more than once"),
                    ));
                    continue;
                }
                seen_kind = true;
                match scalar_field_text(field_node) {
                    Some("requires_child") => kind = Some(CoverageKind::RequiresChild),
                    Some("requires_ref") => kind = Some(CoverageKind::RequiresRef),
                    Some("requires_incoming") => kind = Some(CoverageKind::RequiresIncoming),
                    _ => diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{name}' has unknown kind '{}'",
                            field_node.value.as_display()
                        ),
                    )),
                }
            }
            "source_type" | "target_type" | "child_type" => {
                let (slot, seen) = match field_node.key.as_str() {
                    "source_type" => (&mut source_type, &mut seen_source_type),
                    "target_type" => (&mut target_type, &mut seen_target_type),
                    _ => (&mut child_type, &mut seen_child_type),
                };
                if *seen {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{name}' declares '{}' more than once",
                            field_node.key
                        ),
                    ));
                    continue;
                }
                *seen = true;
                if let Some(reference) =
                    name_ref(path, source, field_node, &owner, dialect, &mut diagnostics)
                {
                    *slot = Some(reference);
                }
            }
            "when_field" | "when_value" | "field" => {
                let (slot, seen) = match field_node.key.as_str() {
                    "when_field" => (&mut when_field, &mut seen_when_field),
                    "when_value" => (&mut when_value, &mut seen_when_value),
                    _ => (&mut field, &mut seen_field),
                };
                if *seen {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{name}' declares '{}' more than once",
                            field_node.key
                        ),
                    ));
                    continue;
                }
                *seen = true;
                match scalar_field_text(field_node) {
                    Some(value) => *slot = Some(value.to_string()),
                    None => diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!(
                            "Field '{}' in coverage rule '{name}' must be a scalar or string",
                            field_node.key
                        ),
                    )),
                }
            }
            "message" => {
                if seen_message {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!("Coverage rule '{name}' declares 'message' more than once"),
                    ));
                } else {
                    seen_message = true;
                    match quoted_string_field_text(field_node) {
                        Some(value) => message = Some(value.to_string()),
                        None => diagnostics.push(profile_error(
                            path,
                            source,
                            field_node.span,
                            dialect.invalid_code,
                            format!(
                                "Field 'message' in coverage rule '{name}' must be a quoted string"
                            ),
                        )),
                    }
                }
            }
            "severity" => {
                if seen_severity {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!("Coverage rule '{name}' declares 'severity' more than once"),
                    ));
                } else {
                    seen_severity = true;
                    match scalar_field_text(field_node) {
                        Some("error") => severity = Severity::Error,
                        Some("warning") => severity = Severity::Warning,
                        _ => diagnostics.push(profile_error(
                            path,
                            source,
                            field_node.span,
                            dialect.invalid_code,
                            format!(
                                "Field 'severity' in coverage rule '{name}' must be error or warning"
                            ),
                        )),
                    }
                }
            }
            "from_type" => {
                if let Some(reference) =
                    name_ref(path, source, field_node, &owner, dialect, &mut diagnostics)
                {
                    from_types.push(reference);
                }
            }
            other => diagnostics.push(profile_error(
                path,
                source,
                field_node.span,
                dialect.invalid_code,
                format!("Unknown field '{other}' in coverage rule '{name}'"),
            )),
        }
    }

    if !seen_kind {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
            format!("Coverage rule '{name}' is missing required field 'kind'"),
        ));
    }

    if let Some(rule_kind) = kind {
        let non_empty = |value: &Option<(String, Span)>| {
            value
                .as_ref()
                .map(|(name, _)| !name.trim().is_empty())
                .unwrap_or(false)
        };
        match rule_kind {
            CoverageKind::RequiresChild => {
                if !non_empty(&source_type) || !non_empty(&child_type) {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        root.header_span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{name}' (requires_child) requires source_type and child_type"
                        ),
                    ));
                }
            }
            CoverageKind::RequiresRef => {
                if !non_empty(&source_type)
                    || field.as_deref().map(str::trim).unwrap_or("").is_empty()
                {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        root.header_span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{name}' (requires_ref) requires source_type and field"
                        ),
                    ));
                }
            }
            CoverageKind::RequiresIncoming => {
                if !non_empty(&target_type) {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        root.header_span,
                        dialect.invalid_code,
                        format!("Coverage rule '{name}' (requires_incoming) requires target_type"),
                    ));
                }
            }
        }
        if when_value.is_some() && when_field.is_none() {
            diagnostics.push(profile_error(
                path,
                source,
                root.header_span,
                dialect.invalid_code,
                format!("Coverage rule '{name}' declares when_value without when_field"),
            ));
        }
    }

    let Some(rule_kind) = kind else {
        return Err(diagnostics);
    };
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    Ok(RawCoverageRule {
        name,
        file: path.to_string(),
        header_span: root.header_span,
        kind: rule_kind,
        source_type,
        target_type,
        when_field,
        when_value,
        child_type,
        field,
        from_types,
        severity,
        message,
    })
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
        let is_stdlib = def.file.starts_with("stdlib/");
        registry.add_type(&def.name, def.owner.as_deref(), is_stdlib);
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
    header_span: Span,
    label: Option<String>,
    components: Vec<String>,
    children: Vec<String>,
    fields: BTreeMap<String, FieldDef>,
    tests: Vec<String>,
    local_types: Vec<String>,
}

/// Assemble the final profile from raw declarations.
pub fn assemble_profile(
    config: ProjectConfig,
    raw_types: Vec<RawTypeDef>,
    raw_coverage: Vec<RawCoverageRule>,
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
        let user_file = !def.file.starts_with("stdlib/");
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
                },
            );
        }

        for (strategy, span) in &def.tests {
            if !config.tests.contains_key(strategy) {
                errors.push(profile_error(
                    &def.file,
                    sources.get(&def.file).map_or("", String::as_str),
                    *span,
                    "E-PROFILE-INVALID",
                    format!("Type '{}' uses the strategy '{strategy}', which {CONFIG_FILE} does not declare as [tests.{strategy}]", def.name),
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
                header_span: def.header_span,
                label: def.label.clone(),
                components,
                children,
                fields,
                tests: def.tests.iter().map(|(name, _)| name.clone()).collect(),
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

    let mut coverage = Vec::new();
    let mut seen_rules: BTreeMap<String, String> = BTreeMap::new();
    for rule in &raw_coverage {
        let source = sources.get(&rule.file).cloned().unwrap_or_default();
        let empty = FileImports::default();
        let imports = imports_by_file.get(&rule.file).unwrap_or(&empty);
        let user_file = !rule.file.starts_with("stdlib/");
        if let Some(previous) = seen_rules.get(&rule.name) {
            diagnostics.push(profile_error(
                &rule.file,
                &source,
                rule.header_span,
                "E-PROFILE-INVALID",
                format!(
                    "Duplicate coverage rule '{}' (already declared in {})",
                    rule.name, previous
                ),
            ));
            continue;
        }
        seen_rules.insert(rule.name.clone(), rule.file.clone());

        let mut errors = Vec::new();
        let mut resolve = |raw: &str, span: Span| -> Option<String> {
            match resolve_type_name_in_context(raw, imports, registry, user_file, None) {
                Ok(name) => Some(name),
                Err(ResolveError::Unknown) => {
                    errors.push(profile_error(
                        &rule.file,
                        &source,
                        span,
                        "E-PROFILE-INVALID",
                        format!(
                            "Type '{raw}' referenced by coverage rule '{}' does not exist",
                            rule.name
                        ),
                    ));
                    None
                }
                Err(ResolveError::ImportRequired) => {
                    errors.push(profile_error(
                        &rule.file,
                        &source,
                        span,
                        "E-IMPORT-REQUIRED",
                        format!(
                            "Type '{raw}' belongs to the standard library and requires a 'use' import in {}",
                            rule.file
                        ),
                    ));
                    None
                }
                Err(ResolveError::LocalOutside { owner }) => {
                    errors.push(profile_error(
                        &rule.file,
                        &source,
                        span,
                        "E-LOCAL-TYPE-OUTSIDE",
                        format!(
                            "Local type '{raw}' is private to '{owner}' and cannot be referenced from coverage rule '{}'",
                            rule.name
                        ),
                    ));
                    None
                }
            }
        };

        let source_type = rule
            .source_type
            .as_ref()
            .and_then(|(raw, span)| resolve(raw, *span));
        let target_type = rule
            .target_type
            .as_ref()
            .and_then(|(raw, span)| resolve(raw, *span));
        let child_type = rule
            .child_type
            .as_ref()
            .and_then(|(raw, span)| resolve(raw, *span));
        let from_types: Vec<String> = rule
            .from_types
            .iter()
            .filter_map(|(raw, span)| {
                if raw == "*" {
                    return Some(raw.clone());
                }
                resolve(raw, *span)
            })
            .collect();

        let had_errors = !errors.is_empty();
        diagnostics.append(&mut errors);
        if had_errors {
            continue;
        }

        coverage.push(CoverageRule {
            name: rule.name.clone(),
            kind: rule.kind,
            source_type,
            target_type,
            when_field: rule.when_field.clone(),
            when_value: rule.when_value.clone(),
            child_type,
            field: rule.field.clone(),
            from_types,
            severity: rule.severity,
            message: rule.message.clone(),
        });
    }

    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let profile = Profile {
        project: config.name,
        ack_limit: config.ack_limit,
        start: config.start,
        types: composed,
        coverage,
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
    let mut tests: BTreeSet<String> = def.tests.iter().cloned().collect();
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
        tests.extend(component_def.tests.iter().cloned());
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

    for child in &def.children {
        children.insert(child.clone());
    }
    for local in &def.local_types {
        children.insert(local.clone());
    }

    stack.pop();
    state.insert(name.to_string(), 2);

    if failed {
        return;
    }

    out.insert(
        name.to_string(),
        TypeDef {
            label: def.label.clone(),
            components,
            fields,
            children: children.into_iter().collect(),
            tests: tests.into_iter().collect(),
            local_types: def.local_types.clone(),
            owner: def.owner.clone(),
            file: (!def.file.starts_with("stdlib/")).then(|| def.file.clone()),
        },
    );
}

fn type_has_field(profile: &Profile, type_name: &str, field_name: &str) -> bool {
    profile
        .types
        .get(type_name)
        .map(|type_def| type_def.fields.contains_key(field_name))
        .unwrap_or(false)
}

fn invalid_profile(diagnostics: &mut Vec<Diagnostic>, message: String) {
    diagnostics.push(Diagnostic::error("E-PROFILE-INVALID", message, CONFIG_FILE));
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

    for rule in &profile.coverage {
        let kind = match rule.kind {
            CoverageKind::RequiresChild => "requires_child",
            CoverageKind::RequiresRef => "requires_ref",
            CoverageKind::RequiresIncoming => "requires_incoming",
        };

        if let Some(source_type) = rule.source_type.as_deref().filter(|s| !s.trim().is_empty()) {
            if !types.contains_key(source_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule '{}' declares source_type '{source_type}' that does not exist in types",
                        rule.name
                    ),
                );
            }
        }
        if let Some(target_type) = rule.target_type.as_deref().filter(|s| !s.trim().is_empty()) {
            if !types.contains_key(target_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule '{}' declares target_type '{target_type}' that does not exist in types",
                        rule.name
                    ),
                );
            }
        }
        if let Some(child_type) = rule.child_type.as_deref().filter(|s| !s.trim().is_empty()) {
            if !types.contains_key(child_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule '{}' declares child_type '{child_type}' that does not exist in types",
                        rule.name
                    ),
                );
            }
        }
        for from_type in &rule.from_types {
            if from_type != "*" && !types.contains_key(from_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule '{}' declares from_type '{from_type}' that does not exist in types",
                        rule.name
                    ),
                );
            }
        }

        match rule.kind {
            CoverageKind::RequiresChild => {
                if let (Some(source_type), Some(field)) = (
                    rule.source_type.as_deref().filter(|s| !s.trim().is_empty()),
                    rule.field.as_deref().filter(|s| !s.trim().is_empty()),
                ) {
                    if types.contains_key(source_type)
                        && !type_has_field(profile, source_type, field)
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_child rule '{}' uses field '{field}' that does not exist in type '{source_type}'",
                                rule.name
                            ),
                        );
                    }
                }
                if let (Some(source_type), Some(when_field)) = (
                    rule.source_type.as_deref().filter(|s| !s.trim().is_empty()),
                    rule.when_field.as_deref().filter(|s| !s.trim().is_empty()),
                ) {
                    if types.contains_key(source_type)
                        && !type_has_field(profile, source_type, when_field)
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_child rule '{}' uses when_field '{when_field}' that does not exist in type '{source_type}'",
                                rule.name
                            ),
                        );
                    }
                }
            }
            CoverageKind::RequiresRef => {
                if let (Some(source_type), Some(field)) = (
                    rule.source_type.as_deref().filter(|s| !s.trim().is_empty()),
                    rule.field.as_deref().filter(|s| !s.trim().is_empty()),
                ) {
                    // `_test` is not a field, but the type says whether it has it.
                    let known = match types.get(source_type) {
                        Some(def) if field == RESERVED_TEST => !def.tests.is_empty(),
                        Some(def) => def.fields.contains_key(field),
                        None => true,
                    };
                    if !known
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_ref rule '{}' uses field '{field}' that does not exist in type '{source_type}'",
                                rule.name
                            ),
                        );
                    }
                }
                if let (Some(source_type), Some(when_field)) = (
                    rule.source_type.as_deref().filter(|s| !s.trim().is_empty()),
                    rule.when_field.as_deref().filter(|s| !s.trim().is_empty()),
                ) {
                    if types.contains_key(source_type)
                        && !type_has_field(profile, source_type, when_field)
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_ref rule '{}' uses when_field '{when_field}' that does not exist in type '{source_type}'",
                                rule.name
                            ),
                        );
                    }
                }
            }
            CoverageKind::RequiresIncoming => {
                if let (Some(target_type), Some(when_field)) = (
                    rule.target_type.as_deref().filter(|s| !s.trim().is_empty()),
                    rule.when_field.as_deref().filter(|s| !s.trim().is_empty()),
                ) {
                    if types.contains_key(target_type)
                        && !type_has_field(profile, target_type, when_field)
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_incoming rule '{}' uses when_field '{when_field}' that does not exist in type '{target_type}'",
                                rule.name
                            ),
                        );
                    }
                }
                if let Some(field) = rule.field.as_deref().filter(|s| !s.trim().is_empty()) {
                    let concrete_sources: Vec<&str> = rule
                        .from_types
                        .iter()
                        .map(String::as_str)
                        .filter(|kind| *kind != "*" && types.contains_key(*kind))
                        .collect();
                    if !concrete_sources.is_empty() {
                        for source_type in concrete_sources {
                            if !type_has_field(profile, source_type, field) {
                                invalid_profile(
                                    &mut diagnostics,
                                    format!(
                                        "The requires_incoming rule '{}' uses field '{field}' that does not exist in source type '{source_type}'",
                                        rule.name
                                    ),
                                );
                            }
                        }
                    } else if !types
                        .values()
                        .any(|type_def| type_def.fields.contains_key(field))
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_incoming rule '{}' uses field '{field}' that does not exist in types",
                                rule.name
                            ),
                        );
                    }
                }
            }
        }
    }

    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Embedded standard-library type files: one `.dall` file per type.
const STDLIB_TYPE_FILES: &[(&str, &str)] = &[
    ("stdlib/ac.dall", include_str!("stdlib/ac.dall")),
    ("stdlib/activity.dall", include_str!("stdlib/activity.dall")),
    ("stdlib/actor.dall", include_str!("stdlib/actor.dall")),
    ("stdlib/adr.dall", include_str!("stdlib/adr.dall")),
    (
        "stdlib/association.dall",
        include_str!("stdlib/association.dall"),
    ),
    ("stdlib/boundary.dall", include_str!("stdlib/boundary.dall")),
    ("stdlib/class.dall", include_str!("stdlib/class.dall")),
    (
        "stdlib/component.dall",
        include_str!("stdlib/component.dall"),
    ),
    ("stdlib/contract.dall", include_str!("stdlib/contract.dall")),
    ("stdlib/decision.dall", include_str!("stdlib/decision.dall")),
    (
        "stdlib/dependency.dall",
        include_str!("stdlib/dependency.dall"),
    ),
    ("stdlib/diagram.dall", include_str!("stdlib/diagram.dall")),
    ("stdlib/entity.dall", include_str!("stdlib/entity.dall")),
    (
        "stdlib/event_contract.dall",
        include_str!("stdlib/event_contract.dall"),
    ),
    ("stdlib/evidence.dall", include_str!("stdlib/evidence.dall")),
    ("stdlib/flow.dall", include_str!("stdlib/flow.dall")),
    ("stdlib/fr.dall", include_str!("stdlib/fr.dall")),
    (
        "stdlib/generalization.dall",
        include_str!("stdlib/generalization.dall"),
    ),
    ("stdlib/include.dall", include_str!("stdlib/include.dall")),
    (
        "stdlib/interface.dall",
        include_str!("stdlib/interface.dall"),
    ),
    ("stdlib/kpi.dall", include_str!("stdlib/kpi.dall")),
    ("stdlib/legal.dall", include_str!("stdlib/legal.dall")),
    ("stdlib/lifeline.dall", include_str!("stdlib/lifeline.dall")),
    ("stdlib/message.dall", include_str!("stdlib/message.dall")),
    ("stdlib/nfr.dall", include_str!("stdlib/nfr.dall")),
    (
        "stdlib/obligation.dall",
        include_str!("stdlib/obligation.dall"),
    ),
    ("stdlib/process.dall", include_str!("stdlib/process.dall")),
    (
        "stdlib/realization.dall",
        include_str!("stdlib/realization.dall"),
    ),
    ("stdlib/risk.dall", include_str!("stdlib/risk.dall")),
    ("stdlib/rule.dall", include_str!("stdlib/rule.dall")),
    ("stdlib/runbook.dall", include_str!("stdlib/runbook.dall")),
    ("stdlib/scenario.dall", include_str!("stdlib/scenario.dall")),
    ("stdlib/source.dall", include_str!("stdlib/source.dall")),
    ("stdlib/state.dall", include_str!("stdlib/state.dall")),
    ("stdlib/term.dall", include_str!("stdlib/term.dall")),
    ("stdlib/testcase.dall", include_str!("stdlib/testcase.dall")),
    (
        "stdlib/transition.dall",
        include_str!("stdlib/transition.dall"),
    ),
    ("stdlib/usecase.dall", include_str!("stdlib/usecase.dall")),
];

/// Embedded standard-library coverage files: one `.dall` file per rule.
const STDLIB_COVERAGE_FILES: &[(&str, &str)] = &[
    (
        "stdlib/coverage/fr-approved-has-ac.dall",
        include_str!("stdlib/coverage/fr-approved-has-ac.dall"),
    ),
    (
        "stdlib/coverage/obligation-active-covered.dall",
        include_str!("stdlib/coverage/obligation-active-covered.dall"),
    ),
];

/// Parse the embedded standard library into raw declarations.
pub fn load_stdlib_definitions() -> Result<(Vec<RawTypeDef>, Vec<RawCoverageRule>), Vec<Diagnostic>>
{
    let mut diagnostics = Vec::new();
    let mut types = Vec::new();
    let mut coverage = Vec::new();

    for (path, source) in STDLIB_TYPE_FILES
        .iter()
        .map(|(path, source)| (*path, *source))
        .chain(
            STDLIB_COVERAGE_FILES
                .iter()
                .map(|(path, source)| (*path, *source)),
        )
    {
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
            Ok((mut file_types, mut file_coverage)) => {
                types.append(&mut file_types);
                coverage.append(&mut file_coverage);
            }
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    if diagnostics.is_empty() {
        Ok((types, coverage))
    } else {
        Err(diagnostics)
    }
}

/// Parse every embedded standard-library file as a [`DefinitionFile`].
pub fn stdlib_definition_files() -> Vec<DefinitionFile> {
    let mut files = Vec::new();
    for (path, source) in STDLIB_TYPE_FILES
        .iter()
        .map(|(path, source)| (*path, *source))
        .chain(
            STDLIB_COVERAGE_FILES
                .iter()
                .map(|(path, source)| (*path, *source)),
        )
    {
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

    let (mut raw_types, mut raw_coverage) = if include_stdlib {
        for file in stdlib_definition_files() {
            sources.insert(file.path.clone(), file.source.clone());
        }
        match load_stdlib_definitions() {
            Ok(value) => value,
            Err(mut errors) => {
                diagnostics.append(&mut errors);
                (Vec::new(), Vec::new())
            }
        }
    } else {
        (Vec::new(), Vec::new())
    };

    for file in &definition_files {
        match parse_definition_file(file) {
            Ok((mut types, mut coverage)) => {
                raw_types.append(&mut types);
                raw_coverage.append(&mut coverage);
            }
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
        raw_coverage,
        &imports_by_file,
        &sources,
        &registry,
    )
}
