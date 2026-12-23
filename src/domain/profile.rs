//! Declarative project profile (`documentall/` directory of `.dall` files) and
//! the embedded standard library.
//!
//! Layout of the project profile:
//!
//! ```text
//! documentall/
//!   project.dall          # `project documentall { name schema use_std }`
//!   types/<name>.dall     # root `type <name> { ... }`
//!   coverage/<name>.dall  # root `coverage <name> { ... }`
//! ```
//!
//! Every profile file is parsed with the real v0 parser. The meta-schema
//! (`type`/`field` and `coverage`) is validated here by the bootstrap code; the
//! `documentall/` directory is reserved and excluded from the document corpus.
//! `use_std = true` merges the embedded standard library (one `.dall` file per
//! type/coverage rule under `src/domain/stdlib/`); user-defined types always
//! override standard-library types with the same name.
//!
//! File loading lives in `adapters::workspace::load_profile` so the domain
//! stays free of filesystem I/O; the root `profile` facade re-exports it.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::domain::model::{line_col, Diagnostic, Field, Node, Severity, Span, Value};
use crate::domain::syntax::parse_str;

pub const PROFILE_DIR: &str = "documentall";
pub const PROFILE_FILE: &str = "documentall/project.dall";
pub const PROFILE_PROJECT_ID: &str = "documentall";
pub const PROFILE_SCHEMA: u32 = 1;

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

/// Bootstrap meta-schema of `documentall/project.dall`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectMeta {
    pub name: String,
    pub schema: u32,
    pub use_std: bool,
}

#[derive(Clone, Copy)]
struct Dialect {
    parse_code: &'static str,
    invalid_code: &'static str,
    reserved_code: &'static str,
}

const USER_DIALECT: Dialect = Dialect {
    parse_code: "E-PROFILE-PARSE",
    invalid_code: "E-PROFILE-INVALID",
    reserved_code: "E-PROFILE-RESERVED",
};

const STDLIB_DIALECT: Dialect = Dialect {
    parse_code: "E-STDLIB-PARSE",
    invalid_code: "E-STDLIB-INVALID",
    reserved_code: "E-STDLIB-INVALID",
};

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

fn parse_document_for_profile(
    path: &str,
    source: &str,
    dialect: Dialect,
) -> Result<Node, Vec<Diagnostic>> {
    parse_str(path, source).map_err(|mut errors| {
        for error in &mut errors {
            error.code = dialect.parse_code.to_string();
        }
        errors
    })
}

/// Parse `documentall/project.dall` using the fixed bootstrap meta-schema.
pub fn parse_project_dall(path: &str, source: &str) -> Result<ProjectMeta, Vec<Diagnostic>> {
    let root = parse_document_for_profile(path, source, USER_DIALECT)?;
    let mut diagnostics = Vec::new();

    if root.kind != "project" {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            USER_DIALECT.invalid_code,
            format!(
                "Profile project file must have root kind 'project', found '{}'",
                root.kind
            ),
        ));
    } else if root.id != PROFILE_PROJECT_ID {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            USER_DIALECT.invalid_code,
            format!(
                "Profile project file must have fixed ID '{PROFILE_PROJECT_ID}', found '{}'",
                root.id
            ),
        ));
    }
    if let Some(child) = root.children.first() {
        diagnostics.push(profile_error(
            path,
            source,
            child.header_span,
            USER_DIALECT.invalid_code,
            format!(
                "Profile project node cannot contain child nodes (found '{}')",
                child.kind
            ),
        ));
    }

    let mut name: Option<String> = None;
    let mut schema: Option<u32> = None;
    let mut use_std: Option<bool> = None;
    let mut seen = [false; 3];

    for field in &root.fields {
        let slot = match field.key.as_str() {
            "name" => 0,
            "schema" => 1,
            "use_std" => 2,
            other => {
                diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    USER_DIALECT.invalid_code,
                    format!("Unknown field '{other}' in profile project file"),
                ));
                continue;
            }
        };
        if seen[slot] {
            diagnostics.push(profile_error(
                path,
                source,
                field.span,
                USER_DIALECT.invalid_code,
                format!(
                    "Profile project file declares '{}' more than once",
                    field.key
                ),
            ));
            continue;
        }
        seen[slot] = true;
        match field.key.as_str() {
            "name" => match &field.value {
                Value::String { value } if !value.trim().is_empty() => {
                    name = Some(value.clone());
                }
                Value::String { .. } => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    USER_DIALECT.invalid_code,
                    "Field 'name' must be a non-empty quoted string",
                )),
                _ => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    USER_DIALECT.invalid_code,
                    "Field 'name' must be a quoted string",
                )),
            },
            "schema" => match &field.value {
                Value::Bare { value } if value.parse::<u32>().ok() == Some(PROFILE_SCHEMA) => {
                    schema = Some(PROFILE_SCHEMA);
                }
                ref other => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    USER_DIALECT.invalid_code,
                    format!(
                        "Field 'schema' must be the bare number {PROFILE_SCHEMA}, found '{}'",
                        other.as_display()
                    ),
                )),
            },
            "use_std" => match &field.value {
                Value::Bare { value } if value == "true" => use_std = Some(true),
                Value::Bare { value } if value == "false" => use_std = Some(false),
                ref other => diagnostics.push(profile_error(
                    path,
                    source,
                    field.span,
                    USER_DIALECT.invalid_code,
                    format!(
                        "Field 'use_std' must be true or false, found '{}'",
                        other.as_display()
                    ),
                )),
            },
            _ => {}
        }
    }

    if !seen[0] {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            USER_DIALECT.invalid_code,
            "Profile project file is missing required field 'name'",
        ));
    }
    if !seen[1] {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            USER_DIALECT.invalid_code,
            "Profile project file is missing required field 'schema'",
        ));
    }

    if diagnostics.is_empty() {
        Ok(ProjectMeta {
            name: name.unwrap_or_default(),
            schema: schema.unwrap_or(PROFILE_SCHEMA),
            use_std: use_std.unwrap_or(false),
        })
    } else {
        Err(diagnostics)
    }
}

/// Parse one `documentall/types/<type>.dall` file.
pub fn parse_type_dall(
    path: &str,
    expected_type: &str,
    source: &str,
) -> Result<TypeDef, Vec<Diagnostic>> {
    parse_meta_type(path, expected_type, source, USER_DIALECT)
}

/// Parse one `documentall/coverage/<rule>.dall` file.
pub fn parse_coverage_dall(
    path: &str,
    expected_id: &str,
    source: &str,
) -> Result<CoverageRule, Vec<Diagnostic>> {
    parse_meta_coverage(path, expected_id, source, USER_DIALECT)
}

/// Assemble a parsed profile and merge the embedded stdlib when `use_std`.
pub fn assemble_profile(
    meta: ProjectMeta,
    types: BTreeMap<String, TypeDef>,
    coverage: Vec<CoverageRule>,
) -> Result<Profile, Vec<Diagnostic>> {
    let _ = meta.schema;
    let mut profile = Profile {
        project: meta.name,
        use_std: meta.use_std,
        types,
        coverage,
    };
    if profile.use_std {
        try_merge_std(&mut profile)?;
    }
    validate_profile(&profile)?;
    Ok(profile)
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

fn non_empty(value: &Option<String>) -> bool {
    value
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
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

fn parse_meta_type(
    path: &str,
    expected_type: &str,
    source: &str,
    dialect: Dialect,
) -> Result<TypeDef, Vec<Diagnostic>> {
    let root = parse_document_for_profile(path, source, dialect)?;

    let mut diagnostics = Vec::new();
    if root.kind != "type" {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
            format!(
                "Profile type file must have a root 'type' node, found '{}'",
                root.kind
            ),
        ));
    } else if root.id != expected_type {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
            format!(
                "Profile type file must declare type '{expected_type}', found '{}'",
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
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        "Root 'type' declares 'label' more than once",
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
                            "Root field 'label' must be a quoted string",
                        )),
                    }
                }
            }
            "allow_children" => {
                let values = allow_children.get_or_insert_with(Vec::new);
                match scalar_field_text(field) {
                    Some(value) if !value.is_empty() => values.push(value.to_string()),
                    Some(_) => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        "Root field 'allow_children' cannot be empty",
                    )),
                    None => diagnostics.push(profile_error(
                        path,
                        source,
                        field.span,
                        dialect.invalid_code,
                        "Root field 'allow_children' must be a scalar or string",
                    )),
                }
            }
            other => diagnostics.push(profile_error(
                path,
                source,
                field.span,
                dialect.invalid_code,
                format!("Unknown root field '{other}' in profile type file"),
            )),
        }
    }

    if let Some(values) = allow_children.as_mut() {
        if values.len() == 1 && values[0] == "none" {
            values.clear();
        } else if values.iter().any(|value| value == "none") {
            diagnostics.push(profile_error(
                path,
                source,
                root.header_span,
                dialect.invalid_code,
                "Root field 'allow_children' accepts 'none' only as its sole value",
            ));
        }
    }

    let mut fields = BTreeMap::new();
    for child in &root.children {
        if child.kind != "field" {
            diagnostics.push(profile_error(
                path,
                source,
                child.header_span,
                dialect.invalid_code,
                format!(
                    "Type '{}' may only contain 'field' children, found '{}'",
                    root.id, child.kind
                ),
            ));
            continue;
        }
        if fields.contains_key(&child.id) {
            diagnostics.push(profile_error(
                path,
                source,
                child.header_span,
                dialect.invalid_code,
                format!(
                    "Type '{}' declares field '{}' more than once",
                    root.id, child.id
                ),
            ));
            continue;
        }
        if child.id.starts_with('_') {
            diagnostics.push(profile_error(
                path,
                source,
                child.header_span,
                dialect.reserved_code,
                format!(
                    "Field '{}' is reserved by the engine and cannot be declared in type '{}'",
                    child.id, root.id
                ),
            ));
            continue;
        }
        if let Some(field_def) =
            parse_meta_field(path, source, &root.id, child, dialect, &mut diagnostics)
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

fn parse_meta_field(
    path: &str,
    source: &str,
    owner: &str,
    node: &Node,
    dialect: Dialect,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<FieldDef> {
    let start_errors = diagnostics.len();
    let field_name = node.id.as_str();
    if !node.children.is_empty() {
        diagnostics.push(profile_error(
            path,
            source,
            node.children[0].header_span,
            dialect.invalid_code,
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
                    let owner_label = format!("field '{owner}.{field_name}'");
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
                    let owner_label = format!("field '{owner}.{field_name}'");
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
                    let owner_label = format!("field '{owner}.{field_name}'");
                    acyclic =
                        parse_meta_bool(path, source, field, &owner_label, dialect, diagnostics);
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

fn parse_meta_coverage(
    path: &str,
    expected_id: &str,
    source: &str,
    dialect: Dialect,
) -> Result<CoverageRule, Vec<Diagnostic>> {
    let root = parse_document_for_profile(path, source, dialect)?;

    let mut diagnostics = Vec::new();
    let start_errors = diagnostics.len();
    if root.kind != "coverage" {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
            format!(
                "Profile coverage file must have a root 'coverage' node, found '{}'",
                root.kind
            ),
        ));
    } else if root.id != expected_id {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
            format!(
                "Profile coverage file must declare rule '{expected_id}', found '{}'",
                root.id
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
            diagnostics.push(profile_error(
                path,
                source,
                field_node.span,
                dialect.invalid_code,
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
            None => diagnostics.push(profile_error(
                path,
                source,
                field_node.span,
                dialect.invalid_code,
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
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!("Coverage rule '{}' declares 'kind' more than once", root.id),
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
                    diagnostics.push(profile_error(
                        path,
                        source,
                        field_node.span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{}' declares 'message' more than once",
                            root.id
                        ),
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
                                "Field 'message' in coverage rule '{}' must be a quoted string",
                                root.id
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
                        _ => diagnostics.push(profile_error(
                            path,
                            source,
                            field_node.span,
                            dialect.invalid_code,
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
                Some(_) => diagnostics.push(profile_error(
                    path,
                    source,
                    field_node.span,
                    dialect.invalid_code,
                    format!(
                        "Field 'from_type' in coverage rule '{}' cannot be empty",
                        root.id
                    ),
                )),
                None => diagnostics.push(profile_error(
                    path,
                    source,
                    field_node.span,
                    dialect.invalid_code,
                    format!(
                        "Field 'from_type' in coverage rule '{}' must be a scalar or string",
                        root.id
                    ),
                )),
            },
            other => diagnostics.push(profile_error(
                path,
                source,
                field_node.span,
                dialect.invalid_code,
                format!("Unknown field '{other}' in coverage rule '{}'", root.id),
            )),
        }
    }

    if !seen_kind {
        diagnostics.push(profile_error(
            path,
            source,
            root.header_span,
            dialect.invalid_code,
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
                    diagnostics.push(profile_error(
                        path,
                        source,
                        root.header_span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{}' (requires_child) requires source_type and child_type",
                            root.id
                        ),
                    ));
                }
            }
            CoverageKind::RequiresRef => {
                if !non_empty(&source_type) || !non_empty(&field) {
                    diagnostics.push(profile_error(
                        path,
                        source,
                        root.header_span,
                        dialect.invalid_code,
                        format!(
                            "Coverage rule '{}' (requires_ref) requires source_type and field",
                            root.id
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
                        format!(
                            "Coverage rule '{}' (requires_incoming) requires target_type",
                            root.id
                        ),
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

fn parse_stdlib_type_str(
    path: &str,
    expected_type: &str,
    source: &str,
) -> Result<TypeDef, Vec<Diagnostic>> {
    parse_meta_type(path, expected_type, source, STDLIB_DIALECT)
}

fn parse_stdlib_coverage_str(path: &str, source: &str) -> Result<CoverageRule, Vec<Diagnostic>> {
    let expected_id = path
        .rsplit('/')
        .next()
        .and_then(|file| file.strip_suffix(".dall"))
        .unwrap_or(path);
    parse_meta_coverage(path, expected_id, source, STDLIB_DIALECT)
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
/// Infallible compatibility wrapper around [`try_merge_std`]:
/// [`assemble_profile`] uses `try_merge_std` directly so malformed stdlib files
/// surface as diagnostics; this entry point panics only if the embedded stdlib
/// is broken. User-defined types with the same name take precedence and
/// merging is idempotent.
pub fn merge_std(profile: &mut Profile) {
    if let Err(errors) = try_merge_std(profile) {
        panic!("embedded standard library is invalid: {errors:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str, use_std: bool) -> ProjectMeta {
        ProjectMeta {
            name: name.into(),
            schema: 1,
            use_std,
        }
    }

    fn build(
        meta: ProjectMeta,
        types: &[(&str, &str)],
        coverage: &[(&str, &str)],
    ) -> Result<Profile, Vec<Diagnostic>> {
        let mut map = BTreeMap::new();
        let mut diagnostics = Vec::new();
        for (name, source) in types {
            match parse_type_dall(&format!("documentall/types/{name}.dall"), name, source) {
                Ok(def) => {
                    map.insert((*name).to_string(), def);
                }
                Err(mut errors) => diagnostics.append(&mut errors),
            }
        }
        let mut rules = Vec::new();
        for (name, source) in coverage {
            match parse_coverage_dall(&format!("documentall/coverage/{name}.dall"), name, source) {
                Ok(rule) => rules.push(rule),
                Err(mut errors) => diagnostics.append(&mut errors),
            }
        }
        if !diagnostics.is_empty() {
            return Err(diagnostics);
        }
        assemble_profile(meta, map, rules)
    }

    fn example_type() -> &'static str {
        r#"type sample {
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
"#
    }

    #[test]
    fn project_dall_requires_fixed_shape_and_schema_1() {
        let meta = parse_project_dall(
            PROFILE_FILE,
            r#"project documentall {
  name: "my-project"
  schema: 1
  use_std: true
}
"#,
        )
        .unwrap();
        assert_eq!(meta.name, "my-project");
        assert_eq!(meta.schema, 1);
        assert!(meta.use_std);

        let defaults = parse_project_dall(
            PROFILE_FILE,
            "project documentall {\n  name: \"p\"\n  schema: 1\n}\n",
        )
        .unwrap();
        assert!(!defaults.use_std);

        let cases = [
            (
                "project other {\n  name: \"x\"\n  schema: 1\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  schema: 1\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  name: \"x\"\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  name: \"x\"\n  schema: 2\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  name: x\n  schema: 1\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  name: \"x\"\n  schema: 1\n  extra: 1\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "project documentall {\n  name: \"x\"\n  schema: 1\n  use_std: maybe\n}\n",
                "E-PROFILE-INVALID",
            ),
            ("project documentall {\n  name: \"x\"\n", "E-PROFILE-PARSE"),
            (
                "fr X {\n  title: \"not a profile\"\n}\n",
                "E-PROFILE-INVALID",
            ),
        ];
        for (source, code) in cases {
            let errors = parse_project_dall(PROFILE_FILE, source).expect_err(source);
            assert!(
                errors.iter().any(|d| d.code == code),
                "{source}: {errors:?}"
            );
            assert!(errors.iter().all(|d| d.file == PROFILE_FILE));
        }
    }

    #[test]
    fn profile_type_and_coverage_meta_schema_are_validated() {
        let def =
            parse_type_dall("documentall/types/sample.dall", "sample", example_type()).unwrap();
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

        let no_children =
            "type empty {\n  allow_children: none\n\n  field title {\n    kind: string\n  }\n}\n";
        let empty = parse_type_dall("documentall/types/empty.dall", "empty", no_children).unwrap();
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
        let rule = parse_coverage_dall(
            "documentall/coverage/sample-rule.dall",
            "sample-rule",
            coverage,
        )
        .unwrap();
        assert_eq!(rule.kind, CoverageKind::RequiresIncoming);
        assert_eq!(rule.target_type.as_deref(), Some("sample"));
        assert_eq!(rule.from_types, vec!["parent_a", "parent_b"]);
        assert_eq!(rule.severity, Severity::Warning);
        assert_eq!(rule.message.as_deref(), Some("Needs a parent"));

        let syntax = parse_coverage_dall(
            "documentall/coverage/bad.dall",
            "bad",
            "coverage bad {\n  # no\n}\n",
        )
        .unwrap_err();
        assert!(syntax.iter().any(|d| d.code == "E-PROFILE-PARSE"));

        let structural = [
            ("type other {\n}\n", "sample", "E-PROFILE-INVALID"),
            (
                "type sample {\n  bogus: x\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field title {\n    required: true\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field title {\n    kind: widget\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field status {\n    kind: enum\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field title {\n    kind: string\n    mystery: true\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field title {\n    kind: string\n    values: x\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
            (
                "type sample {\n  field title {\n    kind: string\n  }\n  weird child {\n  }\n}\n",
                "sample",
                "E-PROFILE-INVALID",
            ),
        ];
        for (source, name, code) in structural {
            let errors =
                parse_type_dall("documentall/types/sample.dall", name, source).expect_err(source);
            assert!(
                errors.iter().any(|d| d.code == code),
                "{source}: {errors:?}"
            );
            assert!(errors
                .iter()
                .all(|d| d.file == "documentall/types/sample.dall"));
        }

        let coverage_cases = [
            ("coverage sample {\n}\n", "E-PROFILE-INVALID"),
            ("coverage sample {\n  kind: other\n}\n", "E-PROFILE-INVALID"),
            (
                "coverage sample {\n  kind: requires_child\n  child_type: ac\n}\n",
                "E-PROFILE-INVALID",
            ),
            (
                "coverage sample {\n  kind: requires_incoming\n  target_type: ac\n  bogus: x\n}\n",
                "E-PROFILE-INVALID",
            ),
        ];
        for (source, code) in coverage_cases {
            let errors = parse_coverage_dall("documentall/coverage/sample.dall", "sample", source)
                .expect_err(source);
            assert!(
                errors.iter().any(|d| d.code == code),
                "{source}: {errors:?}"
            );
        }
    }

    #[test]
    fn reserved_fields_cannot_be_declared_by_profile() {
        let errors = build(
            meta("p", false),
            &[(
                "doc",
                "type doc {\n  field _nid {\n    kind: string\n  }\n\n  field _hash {\n    kind: string\n  }\n}\n",
            )],
            &[],
        )
        .unwrap_err();
        assert_eq!(
            errors
                .iter()
                .filter(|d| d.code == "E-PROFILE-RESERVED")
                .count(),
            2
        );
    }

    #[test]
    fn stdlib_merges_user_override_wins_and_merge_is_idempotent() {
        let profile = build(
            meta("with-std", true),
            &[(
                "fr",
                "type fr {\n  label: \"Custom FR\"\n\n  field status {\n    kind: enum\n    values: draft\n    values: approved\n  }\n\n  field only_this {\n    kind: string\n  }\n}\n",
            )],
            &[],
        )
        .unwrap();
        assert!(profile.use_std);
        assert_eq!(profile.types["fr"].label.as_deref(), Some("Custom FR"));
        assert!(profile.types["fr"].fields.contains_key("only_this"));
        assert!(!profile.types["fr"].fields.contains_key("title"));
        assert!(profile.types.contains_key("ac"));
        assert!(profile.types.contains_key("source"));
        assert!(profile.types.contains_key("class"));
        assert!(profile
            .coverage
            .iter()
            .any(|rule| rule.kind == CoverageKind::RequiresChild
                && rule.source_type.as_deref() == Some("fr")));
        assert!(profile
            .coverage
            .iter()
            .any(|rule| rule.kind == CoverageKind::RequiresIncoming
                && rule.target_type.as_deref() == Some("obligation")));

        let mut profile2 = profile.clone();
        let coverage_len = profile2.coverage.len();
        let types_len = profile2.types.len();
        merge_std(&mut profile2);
        assert_eq!(profile2.coverage.len(), coverage_len);
        assert_eq!(profile2.types.len(), types_len);
    }

    #[test]
    fn stdlib_contains_required_types_and_shapes() {
        let profile = build(meta("std", true), &[], &[]).unwrap();
        for kind in [
            "fr",
            "nfr",
            "ac",
            "adr",
            "process",
            "activity",
            "rule",
            "kpi",
            "boundary",
            "obligation",
            "contract",
            "risk",
            "runbook",
            "term",
            "testcase",
            "evidence",
            "source",
            "diagram",
            "class",
            "interface",
            "component",
            "actor",
            "usecase",
            "state",
            "lifeline",
            "entity",
            "association",
            "generalization",
            "realization",
            "dependency",
            "include",
            "message",
            "transition",
            "flow",
        ] {
            assert!(profile.types.contains_key(kind), "missing std type {kind}");
        }
        let source = &profile.types["source"];
        assert_eq!(source.fields["url"].field_type, FieldType::External);
        assert!(source.fields["url"].required);
        let diagram = &profile.types["diagram"];
        assert_eq!(diagram.fields["kind"].field_type, FieldType::Enum);
        assert!(diagram.fields["shows"].many);
        assert_eq!(diagram.fields["shows"].targets, vec!["*"]);
        assert_eq!(
            profile.types["fr"].allow_children,
            Some(vec!["ac".to_string()])
        );
        assert!(profile.types["adr"].fields["supersedes"].acyclic);
        assert_eq!(profile.coverage.len(), 2);
        let child_rule = &profile.coverage[0];
        assert_eq!(child_rule.kind, CoverageKind::RequiresChild);
        assert_eq!(
            child_rule.message.as_deref(),
            Some("An approved FR must have at least one child AC")
        );
        let incoming_rule = &profile.coverage[1];
        assert_eq!(incoming_rule.kind, CoverageKind::RequiresIncoming);
        assert_eq!(incoming_rule.from_types, vec!["fr", "adr"]);
    }

    #[test]
    fn profile_coherence_is_validated() {
        let cases = [
            (
                "enum empty values",
                vec![("doc", "type doc {\n  field status {\n    kind: enum\n  }\n}\n")],
                vec![],
            ),
            (
                "targets on non-ref",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n    target: doc\n  }\n}\n")],
                vec![],
            ),
            (
                "unknown ref target",
                vec![("doc", "type doc {\n  field link {\n    kind: ref\n    target: missing\n  }\n}\n")],
                vec![],
            ),
            (
                "coverage unknown source_type",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
                vec![("rule", "coverage rule {\n  kind: requires_ref\n  source_type: nope\n  field: title\n}\n")],
            ),
            (
                "coverage unknown target_type",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
                vec![("rule", "coverage rule {\n  kind: requires_incoming\n  target_type: nope\n}\n")],
            ),
            (
                "coverage unknown child_type",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
                vec![("rule", "coverage rule {\n  kind: requires_child\n  source_type: doc\n  child_type: nope\n}\n")],
            ),
            (
                "coverage missing field in source",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
                vec![("rule", "coverage rule {\n  kind: requires_ref\n  source_type: doc\n  field: nope\n}\n")],
            ),
            (
                "coverage missing when_field",
                vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
                vec![("rule", "coverage rule {\n  kind: requires_child\n  source_type: doc\n  child_type: doc\n  when_field: nope\n}\n")],
            ),
        ];
        for (label, types, coverage) in cases {
            let errors = build(meta("p", false), &types, &coverage).expect_err(label);
            assert!(
                errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
                "{label}: {errors:?}"
            );
        }
    }
}
