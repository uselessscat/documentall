//! Declarative project profile (`documentall.toml`) and embedded standard library.
//!
//! [`parse_profile_str`] parses the profile and, when `use_std = true`, merges
//! the embedded standard library ([`merge_std`] / [`try_merge_std`]). Types
//! explicitly defined by the user always win over standard-library types with
//! the same name.
//!
//! The standard library is authored as one `.dall` file per type under
//! `src/domain/stdlib/` plus one `.dall` file per coverage rule under
//! `src/domain/stdlib/coverage/`. Those files use the v0 document syntax as a
//! small meta-schema (`type` / `field` and `coverage`) and are parsed with the
//! real v0 parser ([`crate::domain::syntax::parse_str`]).
//! File loading lives in `adapters::workspace::load_profile` so the domain
//! stays free of filesystem I/O; the root `profile` facade re-exports it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::domain::model::{line_col, Diagnostic, Field, Node, Severity, Span, Value};
use crate::domain::syntax::parse_str;

pub const PROFILE_FILE: &str = "documentall.toml";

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    pub required: bool,
    pub many: bool,
    pub values: Vec<String>,
    pub targets: Vec<String>,
    pub roles: Vec<String>,
    pub acyclic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypeDef {
    pub label: Option<String>,
    pub allow_children: Option<Vec<String>>,
    pub fields: BTreeMap<String, FieldDef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CoverageRule {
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
    pub use_std: bool,
    pub types: BTreeMap<String, TypeDef>,
    pub coverage: Vec<CoverageRule>,
}

fn default_project() -> String {
    "documentall".to_string()
}

fn default_severity() -> Severity {
    Severity::Error
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    #[serde(default = "default_project")]
    project: String,
    #[serde(default)]
    use_std: bool,
    #[serde(default)]
    types: BTreeMap<String, RawTypeDef>,
    #[serde(default)]
    coverage: Vec<RawCoverageRule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTypeDef {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    allow_children: Option<Vec<String>>,
    #[serde(default)]
    fields: BTreeMap<String, RawFieldDef>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFieldDef {
    #[serde(rename = "type")]
    field_type: FieldType,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    many: bool,
    #[serde(default)]
    values: Vec<String>,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    acyclic: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCoverageRule {
    kind: CoverageKind,
    #[serde(default)]
    source_type: Option<String>,
    #[serde(default)]
    target_type: Option<String>,
    #[serde(default)]
    when_field: Option<String>,
    #[serde(default)]
    when_value: Option<String>,
    #[serde(default)]
    child_type: Option<String>,
    #[serde(default)]
    field: Option<String>,
    #[serde(default)]
    from_types: Vec<String>,
    #[serde(default = "default_severity")]
    severity: Severity,
    #[serde(default)]
    message: Option<String>,
}

impl From<RawFieldDef> for FieldDef {
    fn from(raw: RawFieldDef) -> Self {
        Self {
            field_type: raw.field_type,
            required: raw.required,
            many: raw.many,
            values: raw.values,
            targets: raw.targets,
            roles: raw.roles,
            acyclic: raw.acyclic,
        }
    }
}

impl From<RawTypeDef> for TypeDef {
    fn from(raw: RawTypeDef) -> Self {
        Self {
            label: raw.label,
            allow_children: raw.allow_children,
            fields: raw
                .fields
                .into_iter()
                .map(|(name, def)| (name, def.into()))
                .collect(),
        }
    }
}

impl From<RawCoverageRule> for CoverageRule {
    fn from(raw: RawCoverageRule) -> Self {
        Self {
            kind: raw.kind,
            source_type: raw.source_type,
            target_type: raw.target_type,
            when_field: raw.when_field,
            when_value: raw.when_value,
            child_type: raw.child_type,
            field: raw.field,
            from_types: raw.from_types,
            severity: raw.severity,
            message: raw.message,
        }
    }
}

fn non_empty(value: &Option<String>) -> bool {
    value
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// Parse a profile string. When `use_std = true`, the embedded stdlib is merged
/// before returning (user-defined types override stdlib types). Any parse or
/// meta-schema error in the embedded stdlib is returned as a diagnostic list.
pub fn parse_profile_str(text: &str) -> Result<Profile, Vec<Diagnostic>> {
    let mut profile = parse_profile_only(text)?;
    if profile.use_std {
        try_merge_std(&mut profile)?;
    }
    validate_profile(&profile)?;
    Ok(profile)
}

/// Parse only the profile text without merging the stdlib.
fn parse_profile_only(text: &str) -> Result<Profile, Vec<Diagnostic>> {
    let raw: RawProfile = match toml::from_str(text) {
        Ok(raw) => raw,
        Err(err) => {
            let mut diagnostic = Diagnostic::error(
                "E-PROFILE-PARSE",
                format!("Invalid TOML profile: {err}"),
                PROFILE_FILE,
            );
            if let Some(span) = err.span() {
                let (line, column) = line_col(text, span.start);
                diagnostic = diagnostic
                    .at_span(Span::new(span.start, span.end))
                    .at_line_col(line, column);
            }
            return Err(vec![diagnostic]);
        }
    };

    let mut diagnostics = Vec::new();
    let mut types = BTreeMap::new();

    for (type_name, raw_type) in raw.types {
        if type_name.trim().is_empty() {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                "A type name cannot be empty",
                PROFILE_FILE,
            ));
        }
        let type_def: TypeDef = raw_type.into();
        for (field_name, field_def) in &type_def.fields {
            if field_name.trim().is_empty() {
                diagnostics.push(Diagnostic::error(
                    "E-PROFILE-INVALID",
                    format!("Type '{type_name}' contains a field with an empty name"),
                    PROFILE_FILE,
                ));
            }
            if field_name == "nid" || field_name == "hash" {
                diagnostics.push(
                    Diagnostic::error(
                        "E-PROFILE-RESERVED",
                        format!(
                            "Field '{field_name}' is reserved by the engine and cannot be declared in type '{type_name}'"
                        ),
                        PROFILE_FILE,
                    )
                    .on_field(field_name.clone()),
                );
            }
            let _ = field_def;
        }
        types.insert(type_name, type_def);
    }

    let mut coverage = Vec::new();
    for raw_rule in raw.coverage {
        let rule: CoverageRule = raw_rule.into();
        let mut valid = true;
        match rule.kind {
            CoverageKind::RequiresChild => {
                if !non_empty(&rule.source_type) || !non_empty(&rule.child_type) {
                    diagnostics.push(Diagnostic::error(
                        "E-PROFILE-INVALID",
                        "The requires_child rule requires source_type and child_type",
                        PROFILE_FILE,
                    ));
                    valid = false;
                }
            }
            CoverageKind::RequiresRef => {
                if !non_empty(&rule.source_type) || !non_empty(&rule.field) {
                    diagnostics.push(Diagnostic::error(
                        "E-PROFILE-INVALID",
                        "The requires_ref rule requires source_type and field",
                        PROFILE_FILE,
                    ));
                    valid = false;
                }
            }
            CoverageKind::RequiresIncoming => {
                if !non_empty(&rule.target_type) {
                    diagnostics.push(Diagnostic::error(
                        "E-PROFILE-INVALID",
                        "The requires_incoming rule requires target_type",
                        PROFILE_FILE,
                    ));
                    valid = false;
                }
            }
        }
        if rule.when_value.is_some() && rule.when_field.is_none() {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                "The coverage rule declares when_value without when_field",
                PROFILE_FILE,
            ));
            valid = false;
        }
        if valid {
            coverage.push(rule);
        }
    }

    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    Ok(Profile {
        project: raw.project,
        use_std: raw.use_std,
        types,
        coverage,
    })
}

fn invalid_profile(diagnostics: &mut Vec<Diagnostic>, message: String) {
    diagnostics.push(Diagnostic::error(
        "E-PROFILE-INVALID",
        message,
        PROFILE_FILE,
    ));
}

fn type_has_field(profile: &Profile, type_name: &str, field_name: &str) -> bool {
    profile
        .types
        .get(type_name)
        .map(|type_def| type_def.fields.contains_key(field_name))
        .unwrap_or(false)
}

/// Validate cross-references and internal coherence of the merged profile.
fn validate_profile(profile: &Profile) -> Result<(), Vec<Diagnostic>> {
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
                            "Field '{type_name}.{field_name}' declares 'targets' but is not of type ref"
                        ),
                    );
                }
                if !def.roles.is_empty() {
                    invalid_profile(
                        &mut diagnostics,
                        format!(
                            "Field '{type_name}.{field_name}' declares 'roles' but is not of type ref"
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
                        "The {kind} rule declares source_type '{source_type}' that does not exist in types"
                    ),
                );
            }
        }
        if let Some(target_type) = rule.target_type.as_deref().filter(|s| !s.trim().is_empty()) {
            if !types.contains_key(target_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule declares target_type '{target_type}' that does not exist in types"
                    ),
                );
            }
        }
        if let Some(child_type) = rule.child_type.as_deref().filter(|s| !s.trim().is_empty()) {
            if !types.contains_key(child_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule declares child_type '{child_type}' that does not exist in types"
                    ),
                );
            }
        }
        for from_type in &rule.from_types {
            if !types.contains_key(from_type) {
                invalid_profile(
                    &mut diagnostics,
                    format!(
                        "The {kind} rule declares from_types with type '{from_type}' that does not exist in types"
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
                                "The requires_child rule uses field '{field}' that does not exist in type '{source_type}'"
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
                                "The requires_child rule uses when_field '{when_field}' that does not exist in type '{source_type}'"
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
                    if types.contains_key(source_type)
                        && !type_has_field(profile, source_type, field)
                    {
                        invalid_profile(
                            &mut diagnostics,
                            format!(
                                "The requires_ref rule uses field '{field}' that does not exist in type '{source_type}'"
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
                                "The requires_ref rule uses when_field '{when_field}' that does not exist in type '{source_type}'"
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
                                "The requires_incoming rule uses when_field '{when_field}' that does not exist in type '{target_type}'"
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
                                        "The requires_incoming rule uses field '{field}' that does not exist in source type '{source_type}'"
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
                                "The requires_incoming rule uses field '{field}' that does not exist in types"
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

fn stdlib_error(path: &str, source: &str, span: Span, message: impl Into<String>) -> Diagnostic {
    let (line, column) = line_col(source, span.start);
    Diagnostic::error("E-STDLIB-INVALID", message, path)
        .at_span(span)
        .at_line_col(line, column)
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
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<bool> {
    match scalar_field_text(field) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => {
            diagnostics.push(stdlib_error(
                path,
                source,
                field.span,
                format!("Field '{}' in {owner} must be true or false", field.key),
            ));
            None
        }
    }
}

fn parse_stdlib_type_str(
    path: &str,
    expected_type: &str,
    source: &str,
) -> Result<TypeDef, Vec<Diagnostic>> {
    let root = match parse_str(path, source) {
        Ok(root) => root,
        Err(mut errors) => {
            for error in &mut errors {
                error.code = "E-STDLIB-PARSE".to_string();
            }
            return Err(errors);
        }
    };

    let mut diagnostics = Vec::new();
    if root.kind != "type" {
        diagnostics.push(stdlib_error(
            path,
            source,
            root.header_span,
            format!(
                "Stdlib type file must have a root 'type' node, found '{}'",
                root.kind
            ),
        ));
    } else if root.id != expected_type {
        diagnostics.push(stdlib_error(
            path,
            source,
            root.header_span,
            format!(
                "Stdlib type file must declare type '{expected_type}', found '{}'",
                root.id
            ),
        ));
    }

    let mut label: Option<String> = None;
    let mut allow_children: Option<Vec<String>> = None;
    let mut seen_label = false;

    for field in &root.fields {
        match field.key.as_str() {
            "label" => {
                if seen_label {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        "Root 'type' declares 'label' more than once",
                    ));
                } else {
                    seen_label = true;
                    match quoted_string_field_text(field) {
                        Some(value) => label = Some(value.to_string()),
                        None => diagnostics.push(stdlib_error(
                            path,
                            source,
                            field.span,
                            "Root field 'label' must be a quoted string",
                        )),
                    }
                }
            }
            "allow_children" => {
                let values = allow_children.get_or_insert_with(Vec::new);
                match scalar_field_text(field) {
                    Some(value) if !value.is_empty() => values.push(value.to_string()),
                    Some(_) => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        "Root field 'allow_children' cannot be empty",
                    )),
                    None => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        "Root field 'allow_children' must be a scalar or string",
                    )),
                }
            }
            other => diagnostics.push(stdlib_error(
                path,
                source,
                field.span,
                format!("Unknown root field '{other}' in stdlib type file"),
            )),
        }
    }

    if let Some(values) = allow_children.as_mut() {
        if values.len() == 1 && values[0] == "none" {
            values.clear();
        } else if values.iter().any(|value| value == "none") {
            diagnostics.push(stdlib_error(
                path,
                source,
                root.header_span,
                "Root field 'allow_children' accepts 'none' only as its sole value",
            ));
        }
    }

    let mut fields = BTreeMap::new();
    for child in &root.children {
        if child.kind != "field" {
            diagnostics.push(stdlib_error(
                path,
                source,
                child.header_span,
                format!(
                    "Type '{}' may only contain 'field' children, found '{}'",
                    root.id, child.kind
                ),
            ));
            continue;
        }
        if fields.contains_key(&child.id) {
            diagnostics.push(stdlib_error(
                path,
                source,
                child.header_span,
                format!(
                    "Type '{}' declares field '{}' more than once",
                    root.id, child.id
                ),
            ));
            continue;
        }
        if let Some(field_def) = parse_stdlib_field(path, source, &root.id, child, &mut diagnostics)
        {
            fields.insert(child.id.clone(), field_def);
        }
    }

    if diagnostics.is_empty() {
        Ok(TypeDef {
            label,
            allow_children,
            fields,
        })
    } else {
        Err(diagnostics)
    }
}

fn parse_stdlib_field(
    path: &str,
    source: &str,
    owner: &str,
    node: &Node,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<FieldDef> {
    let start_errors = diagnostics.len();
    let field_name = node.id.as_str();
    if !node.children.is_empty() {
        diagnostics.push(stdlib_error(
            path,
            source,
            node.children[0].header_span,
            format!("Field '{owner}.{field_name}' cannot contain child nodes"),
        ));
    }

    let mut kind: Option<FieldType> = None;
    let mut seen_kind = false;
    let mut required: Option<bool> = None;
    let mut seen_required = false;
    let mut many: Option<bool> = None;
    let mut seen_many = false;
    let mut acyclic: Option<bool> = None;
    let mut seen_acyclic = false;
    let mut values: Vec<String> = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    let mut roles: Vec<String> = Vec::new();

    for field in &node.fields {
        match field.key.as_str() {
            "kind" => {
                if seen_kind {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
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
                    None => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!(
                            "Field '{owner}.{field_name}' has unknown kind '{}'",
                            field.value.as_display()
                        ),
                    )),
                }
            }
            "required" => {
                if seen_required {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!("Field '{owner}.{field_name}' declares 'required' more than once"),
                    ));
                } else {
                    seen_required = true;
                    let owner_label = format!("field '{owner}.{field_name}'");
                    required = parse_meta_bool(path, source, field, &owner_label, diagnostics);
                }
            }
            "many" => {
                if seen_many {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!("Field '{owner}.{field_name}' declares 'many' more than once"),
                    ));
                } else {
                    seen_many = true;
                    let owner_label = format!("field '{owner}.{field_name}'");
                    many = parse_meta_bool(path, source, field, &owner_label, diagnostics);
                }
            }
            "acyclic" => {
                if seen_acyclic {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!("Field '{owner}.{field_name}' declares 'acyclic' more than once"),
                    ));
                } else {
                    seen_acyclic = true;
                    let owner_label = format!("field '{owner}.{field_name}'");
                    acyclic = parse_meta_bool(path, source, field, &owner_label, diagnostics);
                }
            }
            "values" | "target" | "role" => {
                let slot = match field.key.as_str() {
                    "values" => &mut values,
                    "target" => &mut targets,
                    _ => &mut roles,
                };
                match scalar_field_text(field) {
                    Some(value) if !value.is_empty() => slot.push(value.to_string()),
                    Some(_) => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!(
                            "Attribute '{}' in field '{owner}.{field_name}' cannot be empty",
                            field.key
                        ),
                    )),
                    None => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field.span,
                        format!(
                            "Attribute '{}' in field '{owner}.{field_name}' must be a scalar or string",
                            field.key
                        ),
                    )),
                }
            }
            other => diagnostics.push(stdlib_error(
                path,
                source,
                field.span,
                format!("Unknown attribute '{other}' in field '{owner}.{field_name}'"),
            )),
        }
    }

    if !seen_kind {
        diagnostics.push(stdlib_error(
            path,
            source,
            node.header_span,
            format!("Field '{owner}.{field_name}' is missing required attribute 'kind'"),
        ));
    }

    if let Some(kind) = kind {
        if kind == FieldType::Enum {
            if values.is_empty() {
                diagnostics.push(stdlib_error(
                    path,
                    source,
                    node.header_span,
                    format!("Enum field '{owner}.{field_name}' must declare at least one 'values'"),
                ));
            }
        } else if !values.is_empty() {
            diagnostics.push(stdlib_error(
                path,
                source,
                node.header_span,
                format!("Field '{owner}.{field_name}' declares 'values' but is not of kind enum"),
            ));
        }
        if kind != FieldType::Ref {
            if !targets.is_empty() {
                diagnostics.push(stdlib_error(
                    path,
                    source,
                    node.header_span,
                    format!(
                        "Field '{owner}.{field_name}' declares 'target' but is not of kind ref"
                    ),
                ));
            }
            if !roles.is_empty() {
                diagnostics.push(stdlib_error(
                    path,
                    source,
                    node.header_span,
                    format!("Field '{owner}.{field_name}' declares 'role' but is not of kind ref"),
                ));
            }
            if acyclic == Some(true) {
                diagnostics.push(stdlib_error(
                    path,
                    source,
                    node.header_span,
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

    Some(FieldDef {
        field_type: kind?,
        required: required.unwrap_or(false),
        many: many.unwrap_or(false),
        values,
        targets,
        roles,
        acyclic: acyclic.unwrap_or(false),
    })
}

fn parse_stdlib_coverage_str(path: &str, source: &str) -> Result<CoverageRule, Vec<Diagnostic>> {
    let root = match parse_str(path, source) {
        Ok(root) => root,
        Err(mut errors) => {
            for error in &mut errors {
                error.code = "E-STDLIB-PARSE".to_string();
            }
            return Err(errors);
        }
    };

    let mut diagnostics = Vec::new();
    let start_errors = diagnostics.len();
    if root.kind != "coverage" {
        diagnostics.push(stdlib_error(
            path,
            source,
            root.header_span,
            format!(
                "Stdlib coverage file must have a root 'coverage' node, found '{}'",
                root.kind
            ),
        ));
    }
    for child in &root.children {
        diagnostics.push(stdlib_error(
            path,
            source,
            child.header_span,
            format!(
                "Coverage rule '{}' cannot contain child nodes (found '{}')",
                root.id, child.kind
            ),
        ));
    }

    let mut kind: Option<CoverageKind> = None;
    let mut seen_kind = false;
    let mut source_type: Option<String> = None;
    let mut seen_source_type = false;
    let mut target_type: Option<String> = None;
    let mut seen_target_type = false;
    let mut when_field: Option<String> = None;
    let mut seen_when_field = false;
    let mut when_value: Option<String> = None;
    let mut seen_when_value = false;
    let mut child_type: Option<String> = None;
    let mut seen_child_type = false;
    let mut field: Option<String> = None;
    let mut seen_field = false;
    let mut message: Option<String> = None;
    let mut seen_message = false;
    let mut severity = Severity::Error;
    let mut seen_severity = false;
    let mut from_types: Vec<String> = Vec::new();

    let set_scalar = |slot: &mut Option<String>,
                      seen: &mut bool,
                      field_node: &Field,
                      diagnostics: &mut Vec<Diagnostic>| {
        if *seen {
            diagnostics.push(stdlib_error(
                path,
                source,
                field_node.span,
                format!(
                    "Coverage rule '{}' declares '{}' more than once",
                    root.id, field_node.key
                ),
            ));
            return;
        }
        *seen = true;
        match scalar_field_text(field_node) {
            Some(value) => *slot = Some(value.to_string()),
            None => diagnostics.push(stdlib_error(
                path,
                source,
                field_node.span,
                format!(
                    "Field '{}' in coverage rule '{}' must be a scalar or string",
                    field_node.key, root.id
                ),
            )),
        }
    };

    for field_node in &root.fields {
        match field_node.key.as_str() {
            "kind" => {
                if seen_kind {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field_node.span,
                        format!("Coverage rule '{}' declares 'kind' more than once", root.id),
                    ));
                    continue;
                }
                seen_kind = true;
                match scalar_field_text(field_node) {
                    Some("requires_child") => kind = Some(CoverageKind::RequiresChild),
                    Some("requires_ref") => kind = Some(CoverageKind::RequiresRef),
                    Some("requires_incoming") => kind = Some(CoverageKind::RequiresIncoming),
                    _ => diagnostics.push(stdlib_error(
                        path,
                        source,
                        field_node.span,
                        format!(
                            "Coverage rule '{}' has unknown kind '{}'",
                            root.id,
                            field_node.value.as_display()
                        ),
                    )),
                }
            }
            "source_type" => set_scalar(
                &mut source_type,
                &mut seen_source_type,
                field_node,
                &mut diagnostics,
            ),
            "target_type" => set_scalar(
                &mut target_type,
                &mut seen_target_type,
                field_node,
                &mut diagnostics,
            ),
            "when_field" => set_scalar(
                &mut when_field,
                &mut seen_when_field,
                field_node,
                &mut diagnostics,
            ),
            "when_value" => set_scalar(
                &mut when_value,
                &mut seen_when_value,
                field_node,
                &mut diagnostics,
            ),
            "child_type" => set_scalar(
                &mut child_type,
                &mut seen_child_type,
                field_node,
                &mut diagnostics,
            ),
            "field" => set_scalar(&mut field, &mut seen_field, field_node, &mut diagnostics),
            "message" => {
                if seen_message {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field_node.span,
                        format!(
                            "Coverage rule '{}' declares 'message' more than once",
                            root.id
                        ),
                    ));
                } else {
                    seen_message = true;
                    match quoted_string_field_text(field_node) {
                        Some(value) => message = Some(value.to_string()),
                        None => diagnostics.push(stdlib_error(
                            path,
                            source,
                            field_node.span,
                            format!(
                                "Field 'message' in coverage rule '{}' must be a quoted string",
                                root.id
                            ),
                        )),
                    }
                }
            }
            "severity" => {
                if seen_severity {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        field_node.span,
                        format!(
                            "Coverage rule '{}' declares 'severity' more than once",
                            root.id
                        ),
                    ));
                } else {
                    seen_severity = true;
                    match scalar_field_text(field_node) {
                        Some("error") => severity = Severity::Error,
                        Some("warning") => severity = Severity::Warning,
                        _ => diagnostics.push(stdlib_error(
                            path,
                            source,
                            field_node.span,
                            format!(
                                "Field 'severity' in coverage rule '{}' must be error or warning",
                                root.id
                            ),
                        )),
                    }
                }
            }
            "from_type" => match scalar_field_text(field_node) {
                Some(value) if !value.is_empty() => from_types.push(value.to_string()),
                Some(_) => diagnostics.push(stdlib_error(
                    path,
                    source,
                    field_node.span,
                    format!(
                        "Field 'from_type' in coverage rule '{}' cannot be empty",
                        root.id
                    ),
                )),
                None => diagnostics.push(stdlib_error(
                    path,
                    source,
                    field_node.span,
                    format!(
                        "Field 'from_type' in coverage rule '{}' must be a scalar or string",
                        root.id
                    ),
                )),
            },
            other => diagnostics.push(stdlib_error(
                path,
                source,
                field_node.span,
                format!("Unknown field '{other}' in coverage rule '{}'", root.id),
            )),
        }
    }

    if !seen_kind {
        diagnostics.push(stdlib_error(
            path,
            source,
            root.header_span,
            format!(
                "Coverage rule '{}' is missing required field 'kind'",
                root.id
            ),
        ));
    }

    if let Some(rule_kind) = kind {
        match rule_kind {
            CoverageKind::RequiresChild => {
                if !non_empty(&source_type) || !non_empty(&child_type) {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        root.header_span,
                        format!(
                            "Coverage rule '{}' (requires_child) requires source_type and child_type",
                            root.id
                        ),
                    ));
                }
            }
            CoverageKind::RequiresRef => {
                if !non_empty(&source_type) || !non_empty(&field) {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        root.header_span,
                        format!(
                            "Coverage rule '{}' (requires_ref) requires source_type and field",
                            root.id
                        ),
                    ));
                }
            }
            CoverageKind::RequiresIncoming => {
                if !non_empty(&target_type) {
                    diagnostics.push(stdlib_error(
                        path,
                        source,
                        root.header_span,
                        format!(
                            "Coverage rule '{}' (requires_incoming) requires target_type",
                            root.id
                        ),
                    ));
                }
            }
        }
        if when_value.is_some() && when_field.is_none() {
            diagnostics.push(stdlib_error(
                path,
                source,
                root.header_span,
                format!(
                    "Coverage rule '{}' declares when_value without when_field",
                    root.id
                ),
            ));
        }
    }

    if diagnostics.len() > start_errors || kind.is_none() {
        return Err(diagnostics);
    }

    let Some(rule_kind) = kind else {
        return Err(diagnostics);
    };

    Ok(CoverageRule {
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

fn load_stdlib() -> Result<(BTreeMap<String, TypeDef>, Vec<CoverageRule>), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut types = BTreeMap::new();

    for (path, source) in STDLIB_TYPE_FILES {
        let name = path
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".dall"))
            .unwrap_or(path);
        match parse_stdlib_type_str(path, name, source) {
            Ok(type_def) => {
                types.insert(name.to_string(), type_def);
            }
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    let mut coverage = Vec::new();
    for (path, source) in STDLIB_COVERAGE_FILES {
        match parse_stdlib_coverage_str(path, source) {
            Ok(rule) => coverage.push(rule),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }

    if diagnostics.is_empty() {
        Ok((types, coverage))
    } else {
        Err(diagnostics)
    }
}

/// Merge the embedded standard library into `profile` when `use_std = true`,
/// returning diagnostics if the embedded `.dall` files are invalid.
///
/// User-defined types with the same name take precedence. Merging is
/// idempotent: standard coverage rules already present are not duplicated.
pub fn try_merge_std(profile: &mut Profile) -> Result<(), Vec<Diagnostic>> {
    if !profile.use_std {
        return Ok(());
    }
    let (std_types, std_coverage) = load_stdlib()?;
    for (name, type_def) in std_types {
        profile.types.entry(name).or_insert(type_def);
    }
    for rule in std_coverage {
        if !profile.coverage.contains(&rule) {
            profile.coverage.push(rule);
        }
    }
    Ok(())
}

/// Merge the embedded standard library into `profile` when `use_std = true`.
///
/// Compatibility wrapper around [`try_merge_std`]. `parse_profile_str` uses
/// `try_merge_std` directly so malformed stdlib files surface as diagnostics;
/// this infallible entry point panics only if the embedded stdlib is broken.
/// User-defined types with the same name take precedence and merging is
/// idempotent.
pub fn merge_std(profile: &mut Profile) {
    if let Err(errors) = try_merge_std(profile) {
        panic!("embedded standard library is invalid: {errors:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply() {
        let profile = parse_profile_str("").unwrap();
        assert_eq!(profile.project, "documentall");
        assert!(!profile.use_std);
        assert!(profile.types.is_empty());
    }

    #[test]
    fn rejects_removed_pattern_field() {
        let text = r#"
[types.fr.fields.title]
type = "string"
pattern = ".*"
"#;
        let errors = parse_profile_str(text).unwrap_err();
        assert!(errors.iter().any(|d| d.code == "E-PROFILE-PARSE"));
    }

    #[test]
    fn rejects_reserved_fields() {
        let text = r#"
[types.fr.fields.hash]
type = "string"
"#;
        let errors = parse_profile_str(text).unwrap_err();
        assert!(errors.iter().any(|d| d.code == "E-PROFILE-RESERVED"));
    }

    #[test]
    fn stdlib_meta_schema_parses_valid_type_and_coverage() {
        let source = r#"type sample {
  label: "Sample type"
  allow_children: child_a
  allow_children: child_b

  field title {
    kind: string
    required: true
  }

  field status {
    kind: enum
    values: draft
    values: "approved"
  }

  field link {
    kind: ref
    many: true
    target: sample
    target: "*"
    role: relates_to
    acyclic: true
  }
}
"#;
        let def = parse_stdlib_type_str("stdlib/sample.dall", "sample", source).unwrap();
        assert_eq!(def.label.as_deref(), Some("Sample type"));
        assert_eq!(
            def.allow_children,
            Some(vec!["child_a".to_string(), "child_b".to_string()])
        );
        assert_eq!(def.fields.len(), 3);
        assert_eq!(def.fields["title"].field_type, FieldType::String);
        assert!(def.fields["title"].required);
        assert_eq!(def.fields["status"].field_type, FieldType::Enum);
        assert_eq!(
            def.fields["status"].values,
            vec!["draft".to_string(), "approved".to_string()]
        );
        assert_eq!(def.fields["link"].targets, vec!["sample", "*"]);
        assert_eq!(def.fields["link"].roles, vec!["relates_to"]);
        assert!(def.fields["link"].many);
        assert!(def.fields["link"].acyclic);

        let no_children = r#"type empty {
  allow_children: none

  field title {
    kind: string
  }
}
"#;
        let empty = parse_stdlib_type_str("stdlib/empty.dall", "empty", no_children).unwrap();
        assert_eq!(empty.allow_children, Some(Vec::new()));
        assert!(!empty.fields["title"].required);

        let coverage = r#"coverage sample-rule {
  kind: requires_incoming
  target_type: sample
  when_field: status
  when_value: approved
  from_type: parent_a
  from_type: "parent_b"
  severity: warning
  message: "Needs a parent"
}
"#;
        let rule = parse_stdlib_coverage_str("stdlib/coverage/sample-rule.dall", coverage).unwrap();
        assert_eq!(rule.kind, CoverageKind::RequiresIncoming);
        assert_eq!(rule.target_type.as_deref(), Some("sample"));
        assert_eq!(rule.from_types, vec!["parent_a", "parent_b"]);
        assert_eq!(rule.severity, Severity::Warning);
        assert_eq!(rule.message.as_deref(), Some("Needs a parent"));
    }

    #[test]
    fn stdlib_meta_schema_reports_parse_and_structure_errors() {
        let syntax_errors =
            parse_stdlib_type_str("stdlib/broken.dall", "broken", "type broken {\n  # no\n}\n")
                .unwrap_err();
        assert!(syntax_errors.iter().any(|d| d.code == "E-STDLIB-PARSE"));
        assert!(syntax_errors.iter().all(|d| d.file == "stdlib/broken.dall"));

        let cases: &[(&str, &str, &str)] = &[
            (
                "stdlib/wrong-root.dall",
                "wrong-root",
                r#"type other {
}
"#,
            ),
            (
                "stdlib/unknown-root.dall",
                "unknown",
                r#"type unknown {
  bogus: x
}
"#,
            ),
            (
                "stdlib/missing-kind.dall",
                "missing-kind",
                r#"type missing_kind {
  field title {
    required: true
  }
}
"#,
            ),
            (
                "stdlib/unknown-kind.dall",
                "unknown-kind",
                r#"type unknown_kind {
  field title {
    kind: widget
  }
}
"#,
            ),
            (
                "stdlib/enum-empty.dall",
                "enum-empty",
                r#"type enum_empty {
  field status {
    kind: enum
  }
}
"#,
            ),
            (
                "stdlib/unknown-attribute.dall",
                "unknown-attribute",
                r#"type unknown_attribute {
  field title {
    kind: string
    mystery: true
  }
}
"#,
            ),
            (
                "stdlib/values-non-enum.dall",
                "values-non-enum",
                r#"type values_non_enum {
  field title {
    kind: string
    values: x
  }
}
"#,
            ),
            (
                "stdlib/children-field.dall",
                "children-field",
                r#"type children_field {
  field title {
    kind: string
  }
  weird child {
  }
}
"#,
            ),
        ];
        for (path, expected_type, source) in cases {
            let errors = parse_stdlib_type_str(path, expected_type, source)
                .expect_err(&format!("expected error for {path}"));
            assert!(
                errors.iter().any(|d| d.code == "E-STDLIB-INVALID"),
                "{path}: {errors:?}"
            );
            assert!(errors.iter().all(|d| d.file == *path));
        }

        let coverage_cases: &[(&str, &str)] = &[
            (
                "stdlib/coverage/missing-kind.dall",
                "coverage sample {\n}\n",
            ),
            (
                "stdlib/coverage/unknown-kind.dall",
                "coverage sample {\n  kind: other\n}\n",
            ),
            (
                "stdlib/coverage/missing-source.dall",
                "coverage sample {\n  kind: requires_child\n  child_type: ac\n}\n",
            ),
            (
                "stdlib/coverage/unknown-field.dall",
                "coverage sample {\n  kind: requires_incoming\n  target_type: ac\n  bogus: x\n}\n",
            ),
        ];
        for (path, source) in coverage_cases {
            let errors = parse_stdlib_coverage_str(path, source)
                .expect_err(&format!("expected error for {path}"));
            assert!(
                errors.iter().any(|d| d.code == "E-STDLIB-INVALID"),
                "{path}: {errors:?}"
            );
            assert!(errors.iter().all(|d| d.file == *path));
        }
    }
}
