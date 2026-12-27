//! Project loading and model validation.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use crate::adapters::clock::validate_date_literal;
use crate::domain::evidence::{is_web_address, parse_link, Evidence, EvidenceStatus, StrategyKind, Unlinked};
use crate::domain::identity::{
    is_reserved_field, is_valid_flag, is_valid_hash, is_valid_nid, is_valid_subtree_hash,
    node_hash, FLAG_VALUES, RESERVED_ACK, RESERVED_FIELDS, RESERVED_FLAG, RESERVED_HASH,
    RESERVED_NID, RESERVED_TEST,
};
use crate::domain::model::{Diagnostic, DiagnosticData, Field, LineIndex, Node, Severity, Span, Value};
use crate::domain::profile::{CheckDef, CheckKind, FieldDef, FieldType, TypeDef};
use crate::operations::ack_index::{ack_hint, AckIndex, AckStatus, W_ACK_MISSING, W_ACK_VERSION, W_REF_STALE};


pub use crate::adapters::workspace::{load_project, LoadedFile, LoadedProject};

const W_TEST_UNLINKED: &str = "W-TEST-UNLINKED";

pub(crate) fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|a, b| {
        let a_start = a.span.map(|s| s.start).unwrap_or(usize::MAX);
        let b_start = b.span.map(|s| s.start).unwrap_or(usize::MAX);
        (
            a.file.as_str(),
            a_start,
            a.code.as_str(),
            a.node.as_deref().unwrap_or(""),
            a.message.as_str(),
        )
            .cmp(&(
                b.file.as_str(),
                b_start,
                b.code.as_str(),
                b.node.as_deref().unwrap_or(""),
                b.message.as_str(),
            ))
    });
}

fn make_diag(
    file_texts: &HashMap<String, LineIndex<'_>>,
    file: &str,
    span: Span,
    code: &str,
    severity: Severity,
    message: String,
) -> Diagnostic {
    let mut diagnostic = Diagnostic {
        operation: None,
        details: None,
        code: code.to_string(),
        severity,
        message,
        file: file.to_string(),
        span: Some(span),
        line: None,
        column: None,
        node: None,
        field: None,
    };
    if let Some(text) = file_texts.get(file) {
        let (line, column) = text.line_col(span.start);
        diagnostic.line = Some(line);
        diagnostic.column = Some(column);
    }
    diagnostic
}

fn value_span(field: &Field) -> Span {
    if field.value_span.end > field.value_span.start {
        field.value_span
    } else {
        field.span
    }
}

fn node_span(node: &Node) -> Span {
    if node.header_span.end > node.header_span.start {
        node.header_span
    } else {
        node.span
    }
}

fn valid_external(raw: &str) -> bool {
    if raw.is_empty() || raw.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(colon) = raw.find(':') else {
        return false;
    };
    if colon == 0 || colon + 1 >= raw.len() {
        return false;
    }
    let scheme = &raw[..colon];
    let mut chars = scheme.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphabetic() => {}
        _ => return false,
    }
    if !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
        return false;
    }
    let rest = &raw[colon + 1..];
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        rest.starts_with("//") && rest.len() > 2
    } else {
        !rest.is_empty()
    }
}

fn value_matches(value: &Value, expected: &str) -> bool {
    match value {
        Value::String { value } | Value::Bare { value } | Value::Prose { value } => {
            value == expected
        }
        Value::Ref { id, .. } => id == expected,
    }
}

fn when_matches(node: &Node, check: &CheckDef) -> bool {
    let Some(when_field) = check.when_field.as_deref() else {
        return true;
    };
    let values: Vec<&Value> = node
        .fields
        .iter()
        .filter(|field| field.key == when_field)
        .map(|field| &field.value)
        .collect();
    if values.is_empty() {
        return false;
    }
    check.when_value.is_empty()
        || values.iter().any(|value| check.when_value.iter().any(|expected| value_matches(value, expected)))
}

/// `start` is a reference of the project to one of its documents.
pub fn missing_start(project: &LoadedProject) -> Option<Diagnostic> {
    let start = project.config.start.as_deref()?;
    if project.find_node(start).is_some() {
        return None;
    }
    let file = project.config_path.as_str();
    let message = format!("{file} declares 'start' document '{start}', which does not exist");
    Some(Diagnostic::error("E-PROFILE-INVALID", message, file))
}

/// Nodes of a local type that are not inside an instance of the type that has
/// it, with the name of that type.
fn outside_their_owner(project: &LoadedProject) -> HashMap<&str, &str> {
    fn walk<'a>(project: &'a LoadedProject, node: &'a Node, above: &mut Vec<&'a str>, out: &mut HashMap<&'a str, &'a str>) {
        let owner = project.registry.local_owners.get(&node.kind);
        if let Some(owner) = owner.filter(|owner| !above.contains(&owner.as_str())) {
            out.insert(&node.id, owner);
        }
        above.push(&node.kind);
        for child in &node.children {
            walk(project, child, above, out);
        }
        above.pop();
    }
    let mut out = HashMap::new();
    for root in project.roots() {
        walk(project, root, &mut Vec::new(), &mut out);
    }
    out
}

/// Everything that is wrong in the documents, whoever is to blame for it.
pub fn find_problems(project: &LoadedProject) -> Vec<Diagnostic> {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let file_texts: HashMap<String, LineIndex<'_>> = project
        .files
        .iter()
        .map(|file| (file.path.clone(), LineIndex::new(&file.bytes)))
        .collect();
    let nodes = project.all_nodes();

    // First definition of each ID wins for lookup purposes; duplicates are diagnosed.
    let mut first_by_id: HashMap<&str, &Node> = HashMap::new();
    for node in &nodes {
        if let Some(previous) = first_by_id.get(node.id.as_str()) {
            let message = format!(
                "Duplicate ID '{}' (already defined in {})",
                node.id, previous.file
            );
            diagnostics.push(
                make_diag(
                    &file_texts,
                    &node.file,
                    node_span(node),
                    "E-ID-DUPLICATE",
                    Severity::Error,
                    message,
                )
                .on_node(node.id.clone()),
            );
        } else {
            first_by_id.insert(node.id.as_str(), *node);
        }
    }

    diagnostics.extend(missing_start(project));

    let mut seen_nids: HashMap<String, String> = HashMap::new();
    let outside = outside_their_owner(project);

    let acks = AckIndex::build(project);
    scan_unresolved_mentions(project, &nodes, &acks, &file_texts, &mut diagnostics);

    for node in &nodes {
        // Explicit identity and local semantic hash are checked before schema lookup.
        validate_node_identity(node, &file_texts, &mut seen_nids, &mut diagnostics);

        // A type migration can leave a reference in a field that no longer
        // exists, or whose new type is text. Its target must still exist.
        for field in &node.fields {
            if let Value::Ref { id, .. } = &field.value {
                if !first_by_id.contains_key(id.as_str()) {
                    diagnostics.push(
                        make_diag(
                            &file_texts,
                            &node.file,
                            value_span(field),
                            "E-REF-NOT-FOUND",
                            Severity::Error,
                            format!("Broken reference: node @{id} does not exist"),
                        )
                        .on_node(&node.id)
                        .on_field(&field.key)
                        .with_details(DiagnosticData::Reference { target: id.clone() }),
                    );
                }
            }
        }
        let Some(type_def) = project.profile.types.get(&node.kind) else {
            diagnostics.push(
                make_diag(
                    &file_texts,
                    &node.file,
                    node_span(node),
                    E_TYPE_UNKNOWN,
                    Severity::Error,
                    format!("Unknown node type '{}'", node.kind),
                )
                .on_node(node.id.clone()),
            );
            continue;
        };

        if let Some(owner) = outside.get(node.id.as_str()) {
            let message = format!(
                "Local type '{}' is private to '{owner}' and can only appear inside an instance of '{owner}'",
                node.kind
            );
            let span = node_span(node);
            diagnostics.push(
                make_diag(&file_texts, &node.file, span, "E-LOCAL-TYPE-OUTSIDE", Severity::Error, message)
                    .on_node(node.id.clone()),
            );
        }

        for child in &node.children {
            let allowed_child = type_def
                .children
                .iter()
                .any(|kind| project.profile.accepts(kind, &child.kind));
            if !allowed_child {
                diagnostics.push(
                    make_diag(
                        &file_texts,
                        &child.file,
                        node_span(child),
                        "E-CHILD-TYPE",
                        Severity::Error,
                        format!(
                            "Child '{}' of type '{}' is not allowed in '{}' ({})",
                            child.id, child.kind, node.kind, node.id
                        ),
                    )
                    .on_node(child.id.clone())
                    .with_details(DiagnosticData::ChildType {
                        parent: node.id.clone(),
                        allowed_children: type_def.children.clone(),
                        kind: child.kind.clone(),
                    }),
                );
            }
        }

        let mut counts: HashMap<&str, usize> = HashMap::new();

        for field in &node.fields {
            if is_reserved_field(&field.key) {
                continue;
            }
            let Some(def) = type_def.fields.get(&field.key) else {
                diagnostics.push(
                    make_diag(
                        &file_texts,
                        &node.file,
                        field.span,
                        "E-FIELD-UNKNOWN",
                        Severity::Error,
                        format!("Unknown field '{}' in type '{}'", field.key, node.kind),
                    )
                    .on_node(node.id.clone())
                    .on_field(field.key.clone()),
                );
                continue;
            };

            let count = counts.entry(field.key.as_str()).or_insert(0);
            *count += 1;
            if *count > 1 && !def.many {
                diagnostics.push(
                    make_diag(
                        &file_texts,
                        &node.file,
                        field.span,
                        "E-FIELD-DUPLICATE",
                        Severity::Error,
                        format!(
                            "Field '{}' repeated and does not allow multiple values",
                            field.key
                        ),
                    )
                    .on_node(node.id.clone())
                    .on_field(field.key.clone()),
                );
            }

            validate_field_value(
                project,
                node,
                field,
                def,
                &first_by_id,
                &file_texts,
                &mut diagnostics,
            );
        }

        for (field_name, def) in &type_def.fields {
            if def.required && !counts.contains_key(field_name.as_str()) {
                diagnostics.push(
                    make_diag(
                        &file_texts,
                        &node.file,
                        node_span(node),
                        "E-FIELD-MISSING",
                        Severity::Error,
                        format!("Missing required field '{}' in '{}'", field_name, node.id),
                    )
                    .on_node(node.id.clone())
                    .on_field(field_name.clone()),
                );
            }
        }
    }

    // Cycles in acyclic reference fields (`supersedes` is always acyclic).
    collect_cycles(project, &first_by_id, &file_texts, &mut diagnostics);

    // Anti-rot acknowledgements (`_ack`) against the derived subtree hashes.
    check_acknowledgements(&acks, &project.config_path, &file_texts, &mut diagnostics);

    // What each type asks of its documents.
    for found in ask_checks(project) {
        for (node, _, _) in found.answers.iter().filter(|(_, status, _)| *status == AnswerStatus::Missing) {
            diagnostics.push(unmet(found.name, found.check, node, &file_texts));
        }
    }

    check_tests(project, &nodes, &file_texts, &mut diagnostics);

    sort_diagnostics(&mut diagnostics);
    diagnostics
}

/// What evidence says against its document, if anything.
fn against(
    project: &LoadedProject,
    node: &Node,
    found: &Evidence,
    file_texts: &HashMap<String, LineIndex<'_>>,
) -> Option<Diagnostic> {
    let code = match found.status {
        EvidenceStatus::Found | EvidenceStatus::Passed | EvidenceStatus::Covered | EvidenceStatus::Unchecked => {
            return None;
        }
        EvidenceStatus::NotFound => "W-TEST-NOT-FOUND",
        EvidenceStatus::Failed => "W-TEST-FAILED",
        EvidenceStatus::NoResult => "W-TEST-NO-RESULT",
        EvidenceStatus::LowCoverage => "W-TEST-COVERAGE",
    };
    let declared = project.profile.types.get(&node.kind).map_or(&[][..], |def| &def.tests);
    let link = (found.strategy.as_str(), found.target.as_str());
    let field = node.fields.iter().filter(|field| field.key == RESERVED_TEST).find(|field| {
        matches!(&field.value, Value::String { value } if parse_link(value, declared) == Ok(link))
    })?;
    let state = found.status.label();
    let message = format!("'{}:{}' of '{}': {state} ({})", link.0, link.1, node.id, found.detail);
    let diagnostic = make_diag(file_texts, &node.file, value_span(field), code, Severity::Warning, message);
    Some(diagnostic.on_node(node.id.clone()).on_field(RESERVED_TEST))
}

/// Every test needs a document that links it, and every `_test` its evidence.
/// A malformed link is an error; the state of the evidence is a warning, like
/// acknowledgements: code changes and runs never prevent reading or editing
/// the documents, and `--strict` is the gate.
fn check_tests(
    project: &LoadedProject,
    nodes: &[&Node],
    file_texts: &HashMap<String, LineIndex<'_>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut linked: BTreeSet<(String, String)> = BTreeSet::new();
    for node in nodes {
        let mut push = |field: &Field, code: &str, severity: Severity, message: String| {
            diagnostics.push(
                make_diag(file_texts, &node.file, value_span(field), code, severity, message)
                    .on_node(node.id.clone())
                    .on_field(RESERVED_TEST),
            );
        };
        let declared = project.profile.types.get(&node.kind).map_or(&[][..], |def| &def.tests);
        let mut fields: BTreeMap<(&str, &str), &Field> = BTreeMap::new();
        for field in node.fields.iter().filter(|field| field.key == RESERVED_TEST) {
            let link = match &field.value {
                Value::String { value } => parse_link(value, declared),
                _ => Err("expected a quoted string".to_string()),
            };
            match link {
                Err(reason) => push(
                    field,
                    "E-TEST-INVALID",
                    Severity::Error,
                    format!("Invalid '_test' in '{}': {reason}", node.id),
                ),
                Ok(link) if fields.contains_key(&link) => push(
                    field,
                    "E-FIELD-DUPLICATE",
                    Severity::Error,
                    format!("Node '{}' repeats '_test' {}:{}", node.id, link.0, link.1),
                ),
                Ok(link) => {
                    let url = project.tests.get(link.0).is_some_and(|known| known.config.kind == StrategyKind::Url);
                    if url && !is_web_address(link.1) {
                        push(
                            field,
                            "E-TEST-INVALID",
                            Severity::Error,
                            format!("Invalid '_test' in '{}': '{}' is not a URL", node.id, link.1),
                        );
                    }
                    fields.insert(link, field);
                }
            }
        }
        let mut told = BTreeSet::new();
        for found in project.evidence(node) {
            if found.kind == StrategyKind::Code {
                linked.insert((found.strategy.clone(), found.target.clone()));
            }
            // A repeated one was already reported as such.
            if told.insert((found.strategy.clone(), found.target.clone())) {
                diagnostics.extend(against(project, node, &found, file_texts));
            }
        }
    }
    let warning = |code: &str, message: String, file: &str| Diagnostic {
        severity: Severity::Warning,
        ..Diagnostic::error(code, message, file)
    };
    for (name, strategy) in &project.tests {
        for (path, reason) in &strategy.broken {
            let message = format!("[tests.{name}] cannot read this report: {reason}");
            diagnostics.push(warning("W-TEST-REPORT", message, path));
        }
        for (id, case) in &strategy.code.cases {
            if linked.contains(&(name.clone(), id.clone())) {
                continue;
            }
            let message = format!(
                "No document links the test '{id}': read the one that describes this behavior, or create it, and add it to its _test (strategy {name})"
            );
            diagnostics.push(
                warning(W_TEST_UNLINKED, message, &case.file)
                    .at_line_col(case.line, 1)
                    .on_field(format!("tests.{name}")),
            );
        }
    }
}

/// Turn into errors the tests without a document of the strategies that ask
/// for it with `unlinked = "error"`. Only `dall check` does it: as an error
/// everywhere, a new test would prevent the very edit that links it.
pub fn enforce_linked_tests(project: &LoadedProject, diagnostics: &mut [Diagnostic]) {
    for diagnostic in diagnostics.iter_mut().filter(|found| found.code == W_TEST_UNLINKED) {
        let strategy = diagnostic.field.as_deref().and_then(|field| field.strip_prefix("tests."));
        if strategy
            .and_then(|name| project.tests.get(name))
            .is_some_and(|found| found.config.unlinked == Unlinked::Error)
        {
            diagnostic.severity = Severity::Error;
        }
    }
}

fn scalar_reserved_text(field: &Field) -> Option<&str> {
    match &field.value {
        Value::String { value } | Value::Bare { value } => Some(value.as_str()),
        _ => None,
    }
}

fn validate_node_identity(
    node: &Node,
    file_texts: &HashMap<String, LineIndex<'_>>,
    seen_nids: &mut HashMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for field in &node.fields {
        if field.key.starts_with('_') && !RESERVED_FIELDS.contains(&field.key.as_str()) {
            diagnostics.push(
                make_diag(
                    file_texts,
                    &node.file,
                    field.span,
                    "E-RESERVED-NAME",
                    Severity::Error,
                    format!(
                        "Reserved field name '{}' is invalid (only _nid, _hash, _ack, _flag and _test are reserved)",
                        field.key
                    ),
                )
                .on_node(node.id.clone())
                .on_field(field.key.clone()),
            );
        }
    }

    let nid_fields: Vec<&Field> = node
        .fields
        .iter()
        .filter(|field| field.key == RESERVED_NID)
        .collect();
    if nid_fields.is_empty() {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                node_span(node),
                "E-NID-MISSING",
                Severity::Error,
                format!(
                    "Node '{}' is missing required reserved field '_nid'",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_NID),
        );
    } else if nid_fields.len() > 1 {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                nid_fields[1].span,
                "E-FIELD-DUPLICATE",
                Severity::Error,
                format!(
                    "Node '{}' declares reserved field '_nid' more than once",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_NID),
        );
    } else {
        let field = nid_fields[0];
        match scalar_reserved_text(field) {
            Some(value) if is_valid_nid(value) => {
                if let Some(previous) = seen_nids.get(value) {
                    diagnostics.push(
                        make_diag(
                            file_texts,
                            &node.file,
                            field.span,
                            "E-NID-DUPLICATE",
                            Severity::Error,
                            format!("duplicate _nid '{}' (already used by {})", value, previous),
                        )
                        .on_node(node.id.clone())
                        .on_field(RESERVED_NID),
                    );
                } else {
                    seen_nids.insert(value.to_string(), node.id.clone());
                }
            }
            _ => diagnostics.push(
                make_diag(
                    file_texts,
                    &node.file,
                    field.span,
                    "E-NID-INVALID",
                    Severity::Error,
                    format!(
                        "Invalid '_nid' in '{}': expected 'n_' + 32 lowercase hex digits",
                        node.id
                    ),
                )
                .on_node(node.id.clone())
                .on_field(RESERVED_NID),
            ),
        }
    }

    let hash_fields: Vec<&Field> = node
        .fields
        .iter()
        .filter(|field| field.key == RESERVED_HASH)
        .collect();
    if hash_fields.is_empty() {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                node_span(node),
                "E-HASH-MISSING",
                Severity::Error,
                format!(
                    "Node '{}' is missing required reserved field '_hash'",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_HASH),
        );
    } else if hash_fields.len() > 1 {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                hash_fields[1].span,
                "E-FIELD-DUPLICATE",
                Severity::Error,
                format!(
                    "Node '{}' declares reserved field '_hash' more than once",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_HASH),
        );
    } else {
        let field = hash_fields[0];
        match scalar_reserved_text(field) {
            Some(value) if is_valid_hash(value) => {
                let expected = node_hash(node);
                if value != expected {
                    diagnostics.push(
                        make_diag(
                            file_texts,
                            &node.file,
                            field.span,
                            E_HASH_MISMATCH,
                            Severity::Error,
                            format!(
                                "declared _hash '{value}' does not match recalculated '{expected}': '{}' was edited without dall; to keep that edit run `dall fmt --write --rehash {}`, or else restore the file",
                                node.id, node.file
                            ),
                        )
                        .on_node(node.id.clone())
                        .on_field(RESERVED_HASH)
                        .with_details(DiagnosticData::HashMismatch {
                            declared: value.into(),
                            actual: expected,
                            file: node.file.clone(),
                            recovery: ["restore".into(), "fmt --rehash".into()],
                        }),
                    );
                }
            }
            _ => diagnostics.push(
                make_diag(
                    file_texts,
                    &node.file,
                    field.span,
                    "E-HASH-INVALID",
                    Severity::Error,
                    format!(
                        "Invalid '_hash' in '{}': expected 'h1_' + 32 lowercase hex digits",
                        node.id
                    ),
                )
                .on_node(node.id.clone())
                .on_field(RESERVED_HASH),
            ),
        }
    }

    let ack_fields: Vec<&Field> = node
        .fields
        .iter()
        .filter(|field| field.key == RESERVED_ACK)
        .collect();
    if ack_fields.len() > 1 {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                ack_fields[1].span,
                "E-FIELD-DUPLICATE",
                Severity::Error,
                format!(
                    "Node '{}' declares reserved field '_ack' more than once",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_ACK),
        );
    } else if let Some(field) = ack_fields.first() {
        match scalar_reserved_text(field) {
            Some(value) if is_valid_subtree_hash(value) => {}
            _ => diagnostics.push(
                make_diag(
                    file_texts,
                    &node.file,
                    field.span,
                    "E-ACK-INVALID",
                    Severity::Error,
                    format!(
                        "Invalid '_ack' in '{}': expected 'h2_' + 32 lowercase hex digits",
                        node.id
                    ),
                )
                .on_node(node.id.clone())
                .on_field(RESERVED_ACK),
            ),
        }
    }

    let flag_fields: Vec<&Field> = node
        .fields
        .iter()
        .filter(|field| field.key == RESERVED_FLAG)
        .collect();
    if flag_fields.len() > 1 {
        diagnostics.push(
            make_diag(
                file_texts,
                &node.file,
                flag_fields[1].span,
                "E-FIELD-DUPLICATE",
                Severity::Error,
                format!(
                    "Node '{}' declares reserved field '_flag' more than once",
                    node.id
                ),
            )
            .on_node(node.id.clone())
            .on_field(RESERVED_FLAG),
        );
    } else if let Some(field) = flag_fields.first() {
        let valid = matches!(&field.value, Value::Bare { value } if is_valid_flag(value));
        if !valid {
            diagnostics.push(
                make_diag(
                    file_texts,
                    &node.file,
                    field.span,
                    "E-FLAG-INVALID",
                    Severity::Error,
                    format!(
                        "Invalid '_flag' in '{}': expected one of {}",
                        node.id,
                        FLAG_VALUES.join(", ")
                    ),
                )
                .on_node(node.id.clone())
                .on_field(RESERVED_FLAG),
            );
        }
    }
}

/// Compare every document node's `_ack` with its current derived subtree hash.
///
/// `_ack` is optional for leaf nodes without incoming typed references and
/// required for every other document node; profile nodes never carry it.
/// Missing acknowledgements are `W-ACK-MISSING` and outdated ones `W-REF-STALE`
/// (both warnings by default; `--strict` promotes them to errors).
fn check_acknowledgements(
    index: &AckIndex,
    config_path: &str,
    file_texts: &HashMap<String, LineIndex<'_>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for entry in index.entries() {
        // Said once for all of them, below.
        if entry.outdated {
            continue;
        }
        // A malformed `_ack` is already an `E-ACK-INVALID` error; do not add a
        // staleness warning on top of it.
        if entry
            .ack
            .as_deref()
            .map(|value| !is_valid_subtree_hash(value))
            .unwrap_or(false)
        {
            continue;
        }
        let affected = if entry.incoming.is_empty() {
            "no incoming references".to_string()
        } else {
            const SHOWN: usize = 5;
            let mut listed: Vec<String> = entry
                .incoming
                .iter()
                .take(SHOWN)
                .map(|reference| match &reference.role {
                    Some(role) => format!("{}.{} as {role}", reference.from, reference.field),
                    None => format!("{}.{}", reference.from, reference.field),
                })
                .collect();
            if entry.incoming.len() > SHOWN {
                listed.push(format!("and {} more", entry.incoming.len() - SHOWN));
            }
            format!("incoming references: {}", listed.join(", "))
        };
        // Once a target is acknowledged, only its hash remembers that it changed.
        let ids = |changed: bool| -> Vec<&str> {
            let all = entry.points_to.keys().map(String::as_str);
            all.filter(|id| !changed || index.entry(id).is_some_and(|target| target.status != AckStatus::Ok))
                .collect()
        };
        let (pending, all) = (ids(true), ids(false));
        let cause = if !pending.is_empty() {
            format!("; it points to {}, also pending", list_ids(&pending))
        } else if !all.is_empty() {
            format!("; it, or something that it points to, changed: {}", list_ids(&all))
        } else {
            String::new()
        };
        match entry.status {
            AckStatus::Ok => {}
            AckStatus::Missing => {
                let reason = match (entry.children, entry.incoming.len()) {
                    (0, 0) => "it has a reference, a mention or a _test".to_string(),
                    (0, count) => format!("it is the target of {count} incoming reference(s)"),
                    (children, 0) => format!("it has {children} child(ren)"),
                    (children, count) => {
                        format!("it has {children} child(ren) and {count} incoming reference(s)")
                    }
                };
                diagnostics.push(
                    make_diag(
                        file_texts,
                        &entry.file,
                        entry.node_span,
                        W_ACK_MISSING,
                        Severity::Warning,
                        format!(
                            "Node '{}' requires an acknowledgement because {reason}; current subtree hash is {}; {}",
                            entry.id,
                            entry.subtree_hash,
                            ack_hint(&entry.id)
                        ),
                    )
                    .on_node(entry.id.clone())
                    .on_field(RESERVED_ACK)
                    .with_details(DiagnosticData::AckMissing {
                        children: entry.children,
                        incoming: entry.incoming.len(),
                        reason,
                    }),
                );
            }
            AckStatus::Stale => {
                let span = entry.ack_span.unwrap_or(entry.node_span);
                diagnostics.push(
                    make_diag(
                        file_texts,
                        &entry.file,
                        span,
                        W_REF_STALE,
                        Severity::Warning,
                        format!(
                            "Node '{}' acknowledgement is stale: '_ack' is '{}' but the current subtree hash is '{}'{cause}; affected {affected}; {}",
                            entry.id,
                            entry.ack.clone().unwrap_or_default(),
                            entry.subtree_hash,
                            ack_hint(&entry.id)
                        ),
                    )
                    .on_node(entry.id.clone())
                    .on_field(RESERVED_ACK)
                    .with_details(DiagnosticData::AckStale {
                        pending_dependencies: pending.into_iter().map(str::to_owned).collect(),
                        ack: entry.ack.clone(),
                        subtree_hash: entry.subtree_hash.clone(),
                    }),
                );
            }
        }
    }
    let outdated = index.entries().iter().filter(|entry| entry.outdated).count();
    if outdated > 0 {
        diagnostics.push(Diagnostic::warning(
            W_ACK_VERSION,
            format!(
                "{outdated} acknowledgement(s) have the hash of an earlier version of dall; inspect with `dall review ack --migrate`"
            ),
            config_path,
        ));
    }
}

fn list_ids(ids: &[&str]) -> String {
    const SHOWN: usize = 5;
    let shown: Vec<String> = ids.iter().take(SHOWN).map(|id| format!("@{id}")).collect();
    match ids.len().saturating_sub(SHOWN) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// Mentions without a node that no acknowledgement has accepted as text.
fn scan_unresolved_mentions(
    project: &LoadedProject,
    nodes: &[&Node],
    index: &AckIndex,
    file_texts: &HashMap<String, LineIndex<'_>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (node, entry) in nodes.iter().zip(index.entries()) {
        for target in &entry.unresolved {
            for field in &node.fields {
                if !project.mentions(node, field).contains(&target.as_str()) {
                    continue;
                }
                diagnostics.push(
                    make_diag(
                        file_texts,
                        &node.file,
                        value_span(field),
                        "W-MENTION-UNRESOLVED",
                        Severity::Warning,
                        format!("Unresolved @{target} mention in field '{}': correct it, write it as `code`, or acknowledge it with --as-text @{target}", field.key),
                    )
                    .on_node(node.id.clone())
                    .on_field(field.key.clone()),
                );
            }
        }
    }
}

/// A document was edited by hand, so its `_hash` is that of another text.
pub const E_HASH_MISMATCH: &str = "E-HASH-MISMATCH";

/// A recoverable mismatch after a type or containment migration.
pub const W_TYPE_STALE: &str = "W-TYPE-STALE";

/// A project type that no document uses and no type composes from.
pub const W_TYPE_UNUSED: &str = "W-TYPE-UNUSED";

/// Warnings for project types that no document instantiates, directly or as a
/// component of another type. Standard-library types are not reported.
pub fn unused_type_diagnostics(project: &LoadedProject) -> Vec<Diagnostic> {
    let kinds = project.all_nodes().into_iter().map(|node| node.kind.as_str());
    let mut diagnostics: Vec<Diagnostic> = project
        .profile
        .unused_types(kinds)
        .into_iter()
        .filter_map(|name| {
            let def = project.profile.types.get(name)?;
            let file = def.file.as_deref()?;
            let source = project
                .profile_files
                .iter()
                .find(|profile_file| profile_file.path == file)
                .map(|profile_file| profile_file.bytes.as_str())
                .unwrap_or("");
            let (line, column) = crate::domain::model::line_col(source, def.span.start);
            Some(
                Diagnostic::warning(
                    W_TYPE_UNUSED,
                    format!(
                        "Unused type '{name}': no document uses it and no type is composed from it; use it or remove it with `dall schema apply`"
                    ),
                    file,
                )
                .at_span(def.span)
                .at_line_col(line, column)
                .on_node(name),
            )
        })
        .collect();
    sort_diagnostics(&mut diagnostics);
    diagnostics
}

/// What a change of a type can make wrong in documents that were right.
const AGAINST_TYPE: &[&str] = &[
    E_TYPE_UNKNOWN,
    "E-LOCAL-TYPE-OUTSIDE",
    "E-CHILD-TYPE",
    "E-FIELD-UNKNOWN",
    "E-FIELD-MISSING",
    "E-FIELD-DUPLICATE",
    "E-FIELD-TYPE",
    "E-ENUM",
    "E-DATE",
    "E-NUMBER",
    "E-BOOL",
    "E-EXTERNAL",
    // A schema may change the allowed target kinds or roles of an existing
    // link. The target must still exist and acyclic fields must stay acyclic.
    "E-REF-TYPE",
    "E-ROLE",
    "E-ROLE-NOT-ALLOWED",
];

const E_TYPE_UNKNOWN: &str = "E-TYPE-UNKNOWN";

/// Whether a diagnostic of `find_problems` is about a document and its type.
pub fn is_against_type(diagnostic: &Diagnostic) -> bool {
    let is_reserved = diagnostic.field.as_deref().is_some_and(is_reserved_field);
    is_unmet_check(diagnostic) || !is_reserved && AGAINST_TYPE.contains(&diagnostic.code.as_str())
}

/// Nodes whose text is not the one that `dall` wrote.
fn edited_by_hand(problems: &[Diagnostic]) -> BTreeSet<String> {
    problems
        .iter()
        .filter(|found| found.code.starts_with("E-HASH-") || found.code.starts_with("E-NID-"))
        .filter_map(|found| found.node.clone())
        .collect()
}

/// Leave as pending what is wrong only because a type changed. It is an error
/// in the nodes that somebody edited by hand, and in those of `edited`.
pub fn settle(mut problems: Vec<Diagnostic>, edited: &BTreeSet<String>) -> Vec<Diagnostic> {
    let by_hand = edited_by_hand(&problems);
    for found in &mut problems {
        let is_edited = found.node.as_ref().is_some_and(|node| by_hand.contains(node) || edited.contains(node));
        if is_edited || is_unmet_check(found) || !is_against_type(found) {
            continue;
        }
        let what_to_do = if found.code == E_TYPE_UNKNOWN {
            "if it has another name now, `rename` in `dall schema apply` changes its documents"
        } else {
            "update it to match its type with `dall apply`"
        };
        found.message = format!("{}; {what_to_do}", found.message);
        found.details.get_or_insert_with(Default::default).code =
            Some(std::mem::replace(&mut found.code, W_TYPE_STALE.to_string()));
        found.severity = Severity::Warning;
    }
    problems
}

pub fn validate_project(project: &LoadedProject) -> Vec<Diagnostic> {
    settle(find_problems(project), &BTreeSet::new())
}

fn validate_field_value(
    project: &LoadedProject,
    node: &Node,
    field: &Field,
    def: &FieldDef,
    first_by_id: &HashMap<&str, &Node>,
    file_texts: &HashMap<String, LineIndex<'_>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let error = |span, code, message: String| {
        make_diag(file_texts, &node.file, span, code, Severity::Error, message)
            .on_node(node.id.clone())
            .on_field(field.key.clone())
    };
    let push = |diagnostics: &mut Vec<Diagnostic>, span, code, message| {
        diagnostics.push(error(span, code, message));
    };

    match def.field_type {
        FieldType::String => {
            if !matches!(field.value, Value::String { .. }) {
                push(
                    diagnostics,
                    value_span(field),
                    "E-FIELD-TYPE",
                    format!("Field '{}' expects a quoted string", field.key),
                );
            }
        }
        FieldType::Prose => {
            if !matches!(field.value, Value::Prose { .. } | Value::String { .. }) {
                push(
                    diagnostics,
                    value_span(field),
                    "E-FIELD-TYPE",
                    format!("Field '{}' expects prose (string or raw block)", field.key),
                );
            }
        }
        FieldType::Scalar => {
            if !matches!(field.value, Value::Bare { .. }) {
                push(
                    diagnostics,
                    value_span(field),
                    "E-FIELD-TYPE",
                    format!("Field '{}' expects a bare scalar token", field.key),
                );
            }
        }
        FieldType::Enum => match &field.value {
            Value::Bare { value } => {
                if !def.values.iter().any(|allowed| allowed == value) {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-ENUM",
                        format!(
                            "Value '{}' is not allowed for '{}' (values: {})",
                            value,
                            field.key,
                            def.values.join(", ")
                        ),
                    );
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects a bare enum value", field.key),
            ),
        },
        FieldType::Date => match &field.value {
            Value::Bare { value } => {
                if !validate_date_literal(value) {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-DATE",
                        format!(
                            "Invalid date '{}' in '{}' (expected YYYY-MM-DD)",
                            value, field.key
                        ),
                    );
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects a bare date YYYY-MM-DD", field.key),
            ),
        },
        FieldType::Number => match &field.value {
            Value::Bare { value } => {
                let parsed = value.parse::<f64>();
                if !matches!(parsed, Ok(number) if number.is_finite()) {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-NUMBER",
                        format!("Invalid number '{}' in '{}'", value, field.key),
                    );
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects a bare number", field.key),
            ),
        },
        FieldType::Bool => match &field.value {
            Value::Bare { value } => {
                if value != "true" && value != "false" {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-BOOL",
                        format!(
                            "Invalid boolean '{}' in '{}' (expected true or false)",
                            value, field.key
                        ),
                    );
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects a bare boolean", field.key),
            ),
        },
        FieldType::Asset => match &field.value {
            Value::String { value } => {
                if project.asset_size(value).is_none() {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-ASSET",
                        format!("Invalid or missing asset '{}' in '{}'", value, field.key),
                    );
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects an asset path as a string", field.key),
            ),
        },
        FieldType::External => {
            let raw = match &field.value {
                Value::String { value } | Value::Bare { value } => Some(value.as_str()),
                _ => None,
            };
            match raw {
                Some(value) if valid_external(value) => {}
                Some(value) => push(
                    diagnostics,
                    value_span(field),
                    "E-EXTERNAL",
                    format!(
                        "Invalid external reference '{}' in '{}' (requires a scheme, e.g. https://)",
                        value, field.key
                    ),
                ),
                None => push(
                    diagnostics,
                    value_span(field),
                    "E-FIELD-TYPE",
                    format!("Field '{}' expects an external reference as a string", field.key),
                ),
            }
        }
        FieldType::Ref => match &field.value {
            Value::Ref { id, role } => {
                if let Some(target) = first_by_id.get(id.as_str()) {
                    let targets_any = def.targets.is_empty()
                        || def
                            .targets
                            .iter()
                            .any(|kind| project.profile.accepts(kind, &target.kind));
                    if !targets_any {
                        diagnostics.push(
                            error(
                                value_span(field),
                                "E-REF-TYPE",
                                format!(
                                    "Reference @{} points to type '{}' not allowed for '{}' (allowed: {})",
                                    id,
                                    target.kind,
                                    field.key,
                                    def.targets.join(", ")
                                ),
                            )
                            .with_details(DiagnosticData::Reference { target: id.clone() }),
                        );
                    }

                    if def.roles.is_empty() {
                        if let Some(role) = role {
                            push(
                                diagnostics,
                                value_span(field),
                                "E-ROLE-NOT-ALLOWED",
                                format!(
                                    "Field '{}' does not allow roles; '{}' was used",
                                    field.key, role
                                ),
                            );
                        }
                    } else {
                        match role {
                            None => push(
                                diagnostics,
                                value_span(field),
                                "E-ROLE",
                                format!(
                                    "Reference @{} in '{}' requires a role (allowed: {})",
                                    id,
                                    field.key,
                                    def.roles.join(", ")
                                ),
                            ),
                            Some(role) if !def.roles.iter().any(|allowed| allowed == role) => push(
                                diagnostics,
                                value_span(field),
                                "E-ROLE",
                                format!(
                                    "Role '{}' is not allowed for '{}' (allowed: {})",
                                    role,
                                    field.key,
                                    def.roles.join(", ")
                                ),
                            ),
                            Some(_) => {}
                        }
                    }
                }
            }
            _ => push(
                diagnostics,
                value_span(field),
                "E-FIELD-TYPE",
                format!("Field '{}' expects an @ID reference", field.key),
            ),
        },
    }
}

fn collect_cycles(
    project: &LoadedProject,
    first_by_id: &HashMap<&str, &Node>,
    file_texts: &HashMap<String, LineIndex<'_>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut adjacency: BTreeMap<String, Vec<(String, Span, String)>> = BTreeMap::new();
    for (id, node) in first_by_id {
        for field in &node.fields {
            let Value::Ref { id: target, .. } = &field.value else {
                continue;
            };
            let cyclic = field.key == "supersedes"
                || project
                    .profile
                    .types
                    .get(&node.kind)
                    .and_then(|type_def| type_def.fields.get(&field.key))
                    .map(|def| def.field_type == FieldType::Ref && def.acyclic)
                    .unwrap_or(false);
            if !cyclic {
                continue;
            }
            adjacency.entry((*id).to_string()).or_default().push((
                target.clone(),
                value_span(field),
                field.key.clone(),
            ));
        }
    }

    let mut ids: Vec<&str> = first_by_id.keys().copied().collect();
    ids.sort_unstable();
    let mut state: HashMap<String, u8> = HashMap::new();
    let mut path: Vec<String> = Vec::new();
    let mut frames: Vec<(String, usize)> = Vec::new();

    for start in ids {
        if state.get(start).copied().unwrap_or(0) != 0 {
            continue;
        }
        state.insert(start.to_string(), 1);
        path.push(start.to_string());
        frames.push((start.to_string(), 0));

        while !frames.is_empty() {
            let idx = frames.len() - 1;
            let current = frames[idx].0.clone();
            let edge = adjacency
                .get(&current)
                .and_then(|edges| edges.get(frames[idx].1))
                .cloned();
            let Some((target, span, field_key)) = edge else {
                frames.pop();
                path.pop();
                state.insert(current, 2);
                continue;
            };
            frames[idx].1 += 1;
            if !first_by_id.contains_key(target.as_str()) {
                continue;
            }
            match state.get(target.as_str()).copied().unwrap_or(0) {
                1 => {
                    let start_pos = path.iter().position(|entry| entry == &target).unwrap_or(0);
                    let mut chain: Vec<&str> =
                        path[start_pos..].iter().map(|s| s.as_str()).collect();
                    chain.push(target.as_str());
                    if let Some(node) = first_by_id.get(current.as_str()) {
                        diagnostics.push(
                            make_diag(
                                file_texts,
                                &node.file,
                                span,
                                "E-CYCLE",
                                Severity::Error,
                                format!("Cycle in {}: {}", field_key, chain.join(" -> ")),
                            )
                            .on_node(node.id.clone())
                            .on_field(field_key),
                        );
                    }
                }
                0 => {
                    state.insert(target.clone(), 1);
                    path.push(target.clone());
                    frames.push((target, 0));
                }
                _ => {}
            }
        }
    }
}

/// Whether a diagnostic says that a document does not meet a check of its
/// type: it is unfinished, but it can be read.
pub fn is_unmet_check(diagnostic: &Diagnostic) -> bool {
    diagnostic.code.starts_with("E-CHECK-") || diagnostic.code.starts_with("W-CHECK-")
}

/// Why a check fails for a document: it does not have what is asked, or its
/// evidence is against it.
#[derive(Clone, Debug)]
pub struct CheckGap<'p> {
    pub name: &'p str,
    pub check: &'p CheckDef,
    pub diagnostic: Diagnostic,
}

/// Everything that makes a check of the project fail, with the same diagnostics that
/// [`validate_project`] reports, by type, check and document.
pub fn check_gaps(project: &LoadedProject) -> Vec<CheckGap<'_>> {
    let file_texts: HashMap<String, LineIndex<'_>> = project
        .files
        .iter()
        .map(|file| (file.path.clone(), LineIndex::new(&file.bytes)))
        .collect();
    let mut gaps = Vec::new();
    for Asked { name, check, answers, .. } in ask_checks(project) {
        for (node, status, told) in answers {
            let reasons: Vec<Diagnostic> = match status {
                AnswerStatus::Missing => vec![unmet(name, check, node, &file_texts)],
                AnswerStatus::Failed => {
                    told.iter().filter_map(|found| against(project, node, found, &file_texts)).collect()
                }
                AnswerStatus::Met | AnswerStatus::Unchecked | AnswerStatus::NotApplicable => Vec::new(),
            };
            gaps.extend(reasons.into_iter().map(|diagnostic| CheckGap { name, check, diagnostic }));
        }
    }
    gaps
}

/// What a check says of a document of its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerStatus {
    Met,
    /// The document does not have what is asked.
    Missing,
    /// It has evidence, which does not support it.
    Failed,
    /// It has evidence that nobody looked at: a program that did not run, or a
    /// URL, which the engine never visits.
    Unchecked,
    /// Not asked, or not yet at the stage of the document.
    NotApplicable,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckAnswer {
    pub node: String,
    pub status: AnswerStatus,
    /// State of its evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// A check of a type and what it says of each of its documents.
#[derive(Clone, Debug)]
pub struct CheckAnswers<'p> {
    pub kind: &'p str,
    pub name: &'p str,
    pub answers: Vec<CheckAnswer>,
}

/// A check of a type and, for each of its documents, what it says and the
/// evidence that explains it.
struct Asked<'p> {
    kind: &'p str,
    name: &'p str,
    check: &'p CheckDef,
    answers: Vec<(&'p Node, AnswerStatus, Vec<Evidence>)>,
}

/// Every check of the types that have documents, by type and name.
pub fn check_answers(project: &LoadedProject) -> Vec<CheckAnswers<'_>> {
    let answer = |(node, status, told): (&Node, AnswerStatus, Vec<Evidence>)| {
        let detail = told.iter().map(Evidence::describe).collect::<Vec<_>>().join("; ");
        CheckAnswer { node: node.id.clone(), status, detail: (!detail.is_empty()).then_some(detail) }
    };
    ask_checks(project)
        .into_iter()
        .map(|asked| CheckAnswers {
            kind: asked.kind,
            name: asked.name,
            answers: asked.answers.into_iter().map(answer).collect(),
        })
        .collect()
}

/// Ask every check, once for all the outputs. Evidence counts at any stage and
/// also when it is optional: once given, it has to support its document.
fn ask_checks(project: &LoadedProject) -> Vec<Asked<'_>> {
    let documents = Documents::new(project);
    let mut out = Vec::new();
    for (kind, def) in &project.profile.types {
        let own = documents.of(kind);
        if own.is_empty() || def.checks.is_empty() {
            continue;
        }
        let evidence: Vec<Vec<Evidence>> = own.iter().map(|node| project.evidence(node)).collect();
        for (name, check) in &def.checks {
            let answers = own.iter().zip(&evidence).map(|(node, evidence)| {
                let mut told: Vec<Evidence> = evidence
                    .iter()
                    .filter(|found| check.kind == CheckKind::Test && found.strategy == check.strategy)
                    .cloned()
                    .collect();
                let status = if told.iter().any(|found| found.status.is_against()) {
                    told.retain(|found| found.status.is_against());
                    AnswerStatus::Failed
                } else if told.iter().any(|found| !found.status.supports()) {
                    AnswerStatus::Unchecked
                } else if !told.is_empty() {
                    AnswerStatus::Met
                } else if check.optional || !when_matches(node, check) {
                    AnswerStatus::NotApplicable
                } else if documents.meets(node, def, check) {
                    AnswerStatus::Met
                } else {
                    AnswerStatus::Missing
                };
                (*node, status, told)
            });
            out.push(Asked { kind, name, check, answers: answers.collect() });
        }
    }
    out
}

/// The documents of a project, as its checks look at them.
struct Documents<'a> {
    project: &'a LoadedProject,
    known: BTreeSet<&'a str>,
    by_kind: HashMap<&'a str, Vec<&'a Node>>,
    /// Type and field of the references to each document from others.
    incoming: HashMap<&'a str, Vec<(&'a str, &'a str)>>,
}

impl<'a> Documents<'a> {
    fn new(project: &'a LoadedProject) -> Self {
        let mut known = BTreeSet::new();
        let mut incoming: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
        let mut by_kind: HashMap<&str, Vec<&Node>> = HashMap::new();
        for node in project.all_nodes() {
            known.insert(node.id.as_str());
            by_kind.entry(node.kind.as_str()).or_default().push(node);
            for field in &node.fields {
                if let Value::Ref { id, .. } = &field.value {
                    if id != &node.id {
                        incoming.entry(id.as_str()).or_default().push((&node.kind, &field.key));
                    }
                }
            }
        }
        Self { project, known, by_kind, incoming }
    }

    fn of(&self, kind: &str) -> &[&'a Node] {
        self.by_kind.get(kind).map_or(&[][..], Vec::as_slice)
    }

    /// Whether a document has what a check of its type asks, at any stage.
    fn meets(&self, node: &Node, def: &TypeDef, check: &CheckDef) -> bool {
        let profile = &self.project.profile;
        match check.kind {
            CheckKind::Field => node.fields.iter().filter(|field| Some(&field.key) == check.field.as_ref()).any(
                |field| match &field.value {
                    Value::Ref { id, .. } => self.known.contains(id.trim()),
                    Value::String { value } | Value::Bare { value } | Value::Prose { value } => !value.trim().is_empty(),
                },
            ),
            CheckKind::Child => {
                node.children.iter().any(|child| check.child.as_ref().is_some_and(|wanted| profile.accepts(wanted, &child.kind)))
            }
            CheckKind::Incoming => self.incoming.get(node.id.as_str()).is_some_and(|sources| {
                sources.iter().any(|(source, field)| {
                    (check.from.is_empty() || check.from.iter().any(|from| profile.accepts(from, source)))
                        && check.field.as_ref().is_none_or(|wanted| wanted == field)
                })
            }),
            CheckKind::Test => node.fields.iter().filter(|field| field.key == RESERVED_TEST).any(|field| {
                matches!(&field.value, Value::String { value }
                    if parse_link(value, &def.tests).is_ok_and(|(strategy, _)| strategy == check.strategy))
            }),
        }
    }
}

fn unmet(name: &str, check: &CheckDef, node: &Node, file_texts: &HashMap<String, LineIndex<'_>>) -> Diagnostic {
    let prefix = if check.severity == Severity::Error { "E" } else { "W" };
    let (suffix, field, asked) = match check.kind {
        CheckKind::Field => {
            let field = check.field.as_deref().unwrap_or_default();
            ("FIELD", Some(field), format!("the field '{field}'"))
        }
        CheckKind::Child => ("CHILD", None, format!("a child '{}'", check.child.as_deref().unwrap_or_default())),
        CheckKind::Incoming => {
            let from = if check.from.is_empty() { String::new() } else { format!(" from {}", check.from.join(" or ")) };
            let field = check.field.as_ref().map_or(String::new(), |field| format!(" in '{field}'"));
            ("INCOMING", None, format!("a reference to it{from}{field}"))
        }
        CheckKind::Test => ("TEST", Some(RESERVED_TEST), format!("a '_test' of {}", check.strategy)),
    };
    let reason = check.message.clone().unwrap_or_else(|| {
        let stage = check.scope().map_or(String::new(), |scope| format!(" with {scope}"));
        format!("'{}'{stage} needs {asked}", node.id)
    });
    let diagnostic = make_diag(
        file_texts,
        &node.file,
        node_span(node),
        &format!("{prefix}-CHECK-{suffix}"),
        check.severity,
        format!("{reason} (check {name} of {})", check.origin),
    )
    .on_node(node.id.clone())
    .with_details(DiagnosticData::Check {
        check: name.into(),
        when_field: check.when_field.clone(),
        field: check.field.clone(),
        strategy: check.strategy.clone(),
    });
    match field {
        Some(field) => diagnostic.on_field(field),
        None => diagnostic,
    }
}
