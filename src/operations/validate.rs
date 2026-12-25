//! Project loading and model validation.

use std::collections::{BTreeMap, BTreeSet, HashMap};


use crate::adapters::clock::validate_date_literal;
use crate::adapters::workspace::{asset_exists_under_root};
use crate::domain::evidence::{parse_link, EvidenceStatus, StrategyKind, Unlinked};
use crate::domain::identity::{
    is_reserved_field, is_valid_flag, is_valid_hash, is_valid_nid, is_valid_subtree_hash,
    node_hash, FLAG_VALUES, RESERVED_ACK, RESERVED_FIELDS, RESERVED_FLAG, RESERVED_HASH,
    RESERVED_NID, RESERVED_TEST,
};
use crate::domain::model::{line_col, Diagnostic, Field, Node, Severity, Span, Value};
use crate::domain::profile::{CoverageKind, CoverageRule, FieldDef, FieldType};
use crate::operations::ack::{ack_hint, AckIndex, AckStatus, W_ACK_MISSING, W_REF_STALE};

use crate::operations::query::field_mentions;

pub use crate::adapters::workspace::{load_project, LoadedFile, LoadedProject};

const W_TEST_UNLINKED: &str = "W-TEST-UNLINKED";

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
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
    file_texts: &HashMap<String, &str>,
    file: &str,
    span: Span,
    code: &str,
    severity: Severity,
    message: String,
) -> Diagnostic {
    let mut diagnostic = Diagnostic {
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
        let (line, column) = line_col(text, span.start);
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

fn when_matches(node: &Node, rule: &CoverageRule) -> bool {
    let Some(when_field) = rule.when_field.as_deref() else {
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
    match rule.when_value.as_deref() {
        None => true,
        Some(expected) => values.iter().any(|value| value_matches(value, expected)),
    }
}

fn validate_project_internal(project: &LoadedProject) -> Vec<Diagnostic> {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let file_texts: HashMap<String, &str> = project
        .files
        .iter()
        .map(|file| (file.path.clone(), file.bytes.as_str()))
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

    if let Some(start) = project.config.start.as_deref() {
        if !first_by_id.contains_key(start) {
            diagnostics.push(Diagnostic::error(
                "E-PROFILE-INVALID",
                format!(
                    "{} declares 'start' document '{start}', which does not exist",
                    project.config_path
                ),
                project.config_path.as_str(),
            ));
        }
    }

    let mut seen_nids: HashMap<String, String> = HashMap::new();

    let acks = AckIndex::build(project);
    scan_unresolved_mentions(project, &nodes, &acks, &file_texts, &mut diagnostics);

    for node in &nodes {
        // Explicit identity and local semantic hash are checked before schema lookup.
        validate_node_identity(node, &file_texts, &mut seen_nids, &mut diagnostics);

        let Some(type_def) = project.profile.types.get(&node.kind) else {
            diagnostics.push(
                make_diag(
                    &file_texts,
                    &node.file,
                    node_span(node),
                    "E-TYPE-UNKNOWN",
                    Severity::Error,
                    format!("Unknown node type '{}'", node.kind),
                )
                .on_node(node.id.clone()),
            );
            continue;
        };

        for child in &node.children {
            let allowed_child = type_def
                .children
                .iter()
                .any(|kind| kind == "*" || kind == &child.kind);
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
                    .on_node(child.id.clone()),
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
    check_acknowledgements(&acks, &file_texts, &mut diagnostics);

    // Coverage rules from the profile.
    let mut gaps = Vec::new();
    check_coverage(project, &nodes, &first_by_id, &file_texts, &mut gaps);
    diagnostics.extend(gaps.into_iter().map(|gap| gap.diagnostic));

    check_tests(project, &nodes, &file_texts, &mut diagnostics);

    sort_diagnostics(&mut diagnostics);
    diagnostics
}

/// Every test needs a document that links it, and every `_test` its evidence.
/// A malformed link is an error; the state of the evidence is a warning, like
/// acknowledgements: code changes and runs never prevent reading or editing
/// the documents, and `--strict` is the gate.
fn check_tests(
    project: &LoadedProject,
    nodes: &[&Node],
    file_texts: &HashMap<String, &str>,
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
                    if url && !link.1.starts_with("https://") && !link.1.starts_with("http://") {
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
        for found in project.evidence(node) {
            if found.kind == StrategyKind::Code {
                linked.insert((found.strategy.clone(), found.target.clone()));
            }
            let code = match found.status {
                EvidenceStatus::Found
                | EvidenceStatus::Passed
                | EvidenceStatus::Covered
                | EvidenceStatus::Unchecked => continue,
                EvidenceStatus::NotFound => "W-TEST-NOT-FOUND",
                EvidenceStatus::Failed => "W-TEST-FAILED",
                EvidenceStatus::NoResult => "W-TEST-NO-RESULT",
                EvidenceStatus::LowCoverage => "W-TEST-COVERAGE",
            };
            if let Some(field) = fields.get(&(found.strategy.as_str(), found.target.as_str())) {
                let state = found.status.label();
                let link = format!("{}:{}", found.strategy, found.target);
                let message = format!("'{link}' of '{}': {state} ({})", node.id, found.detail);
                push(field, code, Severity::Warning, message);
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
    file_texts: &HashMap<String, &str>,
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
                            "E-HASH-MISMATCH",
                            Severity::Error,
                            format!(
                                "declared _hash '{}' does not match recalculated '{}'",
                                value, expected
                            ),
                        )
                        .on_node(node.id.clone())
                        .on_field(RESERVED_HASH),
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
    file_texts: &HashMap<String, &str>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for entry in index.entries() {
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
            let listed: Vec<String> = entry
                .incoming
                .iter()
                .map(|reference| match &reference.role {
                    Some(role) => format!("{}.{} as {role}", reference.from, reference.field),
                    None => format!("{}.{}", reference.from, reference.field),
                })
                .collect();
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
                            ack_hint(&entry.id, &entry.subtree_hash)
                        ),
                    )
                    .on_node(entry.id.clone())
                    .on_field(RESERVED_ACK),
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
                            ack_hint(&entry.id, &entry.subtree_hash)
                        ),
                    )
                    .on_node(entry.id.clone())
                    .on_field(RESERVED_ACK),
                );
            }
        }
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
    file_texts: &HashMap<String, &str>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (node, entry) in nodes.iter().zip(index.entries()) {
        for target in &entry.unresolved {
            for field in &node.fields {
                if !field_mentions(project, node, field).contains(&target.as_str()) {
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

pub fn validate_project(project: &LoadedProject) -> Vec<Diagnostic> {
    validate_project_internal(project)
}

fn validate_field_value(
    project: &LoadedProject,
    node: &Node,
    field: &Field,
    def: &FieldDef,
    first_by_id: &HashMap<&str, &Node>,
    file_texts: &HashMap<String, &str>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let push = |diagnostics: &mut Vec<Diagnostic>, span, code, message: String| {
        diagnostics.push(
            make_diag(file_texts, &node.file, span, code, Severity::Error, message)
                .on_node(node.id.clone())
                .on_field(field.key.clone()),
        );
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
                if !asset_exists_under_root(&project.root_dir, value) {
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
                            .any(|kind| kind == "*" || kind == &target.kind);
                    if !targets_any {
                        push(
                            diagnostics,
                            value_span(field),
                            "E-REF-TYPE",
                            format!(
                                "Reference @{} points to type '{}' not allowed for '{}' (allowed: {})",
                                id,
                                target.kind,
                                field.key,
                                def.targets.join(", ")
                            ),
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
                } else {
                    push(
                        diagnostics,
                        value_span(field),
                        "E-REF-NOT-FOUND",
                        format!("Broken reference: node @{} does not exist", id),
                    );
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
    file_texts: &HashMap<String, &str>,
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

fn coverage_code(rule: &CoverageRule, kind: &str) -> String {
    let prefix = match rule.severity {
        Severity::Error => "E",
        Severity::Warning => "W",
    };
    format!("{prefix}-COVERAGE-{kind}")
}

fn coverage_diag(
    rule: &CoverageRule,
    node: &Node,
    file_texts: &HashMap<String, &str>,
    kind: &str,
    field: Option<&str>,
    message: String,
) -> Diagnostic {
    let mut diagnostic = make_diag(
        file_texts,
        &node.file,
        node_span(node),
        &coverage_code(rule, kind),
        rule.severity,
        message,
    )
    .on_node(node.id.clone());
    if let Some(field) = field {
        diagnostic = diagnostic.on_field(field.to_string());
    }
    diagnostic
}

/// One unmet coverage rule on one node, keeping the rule that produced it.
#[derive(Clone, Debug)]
pub struct CoverageGap<'p> {
    pub rule: &'p CoverageRule,
    pub diagnostic: Diagnostic,
}

/// Unmet coverage rules of the project, in the same order and with the same
/// diagnostics reported by [`validate_project`] before its global sort.
pub fn coverage_gaps(project: &LoadedProject) -> Vec<CoverageGap<'_>> {
    let file_texts: HashMap<String, &str> = project
        .files
        .iter()
        .map(|file| (file.path.clone(), file.bytes.as_str()))
        .collect();
    let nodes = project.all_nodes();
    let mut first_by_id: HashMap<&str, &Node> = HashMap::new();
    for node in &nodes {
        first_by_id.entry(node.id.as_str()).or_insert(node);
    }
    let mut gaps = Vec::new();
    check_coverage(project, &nodes, &first_by_id, &file_texts, &mut gaps);
    gaps
}

fn check_coverage<'a, 'p>(
    project: &'p LoadedProject,
    nodes: &'a [&'a Node],
    first_by_id: &HashMap<&str, &Node>,
    file_texts: &HashMap<String, &str>,
    gaps: &mut Vec<CoverageGap<'p>>,
) {
    let mut incoming: HashMap<&str, Vec<(&Node, &Field)>> = HashMap::new();
    for node in nodes {
        let node_ref = *node;
        for field in &node_ref.fields {
            if let Value::Ref { id, .. } = &field.value {
                if id != &node_ref.id {
                    incoming
                        .entry(id.as_str())
                        .or_default()
                        .push((node_ref, field));
                }
            }
        }
    }

    for rule in &project.profile.coverage {
        match rule.kind {
            CoverageKind::RequiresChild => {
                let (Some(source_type), Some(child_type)) =
                    (rule.source_type.as_deref(), rule.child_type.as_deref())
                else {
                    continue;
                };
                for node in nodes {
                    if node.kind != source_type || !when_matches(node, rule) {
                        continue;
                    }
                    let has_child = node.children.iter().any(|child| child.kind == child_type);
                    if !has_child {
                        let message = rule.message.clone().unwrap_or_else(|| {
                            format!(
                                "Node '{}' ({}) requires at least one child of type '{}'",
                                node.id, node.kind, child_type
                            )
                        });
                        gaps.push(CoverageGap {
                            rule,
                            diagnostic: coverage_diag(
                                rule,
                                node,
                                file_texts,
                                "REQUIRES_CHILD",
                                None,
                                message,
                            ),
                        });
                    }
                }
            }
            CoverageKind::RequiresRef => {
                let (Some(source_type), Some(field_name)) =
                    (rule.source_type.as_deref(), rule.field.as_deref())
                else {
                    continue;
                };
                let expects_ref = project
                    .profile
                    .types
                    .get(source_type)
                    .and_then(|type_def| type_def.fields.get(field_name))
                    .map(|def| def.field_type == FieldType::Ref)
                    .unwrap_or(false);
                for node in nodes {
                    if node.kind != source_type || !when_matches(node, rule) {
                        continue;
                    }
                    let has_field = node.fields.iter().any(|field| {
                        if field.key != field_name {
                            return false;
                        }
                        match &field.value {
                            Value::Ref { id, .. } => {
                                let id = id.trim();
                                if id.is_empty() {
                                    false
                                } else {
                                    !expects_ref || first_by_id.contains_key(id)
                                }
                            }
                            Value::String { value }
                            | Value::Bare { value }
                            | Value::Prose { value } => !expects_ref && !value.trim().is_empty(),
                        }
                    });
                    if !has_field {
                        let message = rule.message.clone().unwrap_or_else(|| {
                            format!(
                                "Node '{}' ({}) requires field '{}'",
                                node.id, node.kind, field_name
                            )
                        });
                        gaps.push(CoverageGap {
                            rule,
                            diagnostic: coverage_diag(
                                rule,
                                node,
                                file_texts,
                                "REQUIRES_REF",
                                Some(field_name),
                                message,
                            ),
                        });
                    }
                }
            }
            CoverageKind::RequiresIncoming => {
                let Some(target_type) = rule.target_type.as_deref() else {
                    continue;
                };
                for node in nodes {
                    if node.kind != target_type || !when_matches(node, rule) {
                        continue;
                    }
                    let has_incoming = incoming
                        .get(node.id.as_str())
                        .map(|sources| {
                            sources.iter().any(|(source, field)| {
                                if !rule.from_types.is_empty()
                                    && !rule
                                        .from_types
                                        .iter()
                                        .any(|kind| kind == "*" || kind == &source.kind)
                                {
                                    return false;
                                }
                                if let Some(required_field) = rule.field.as_deref() {
                                    if field.key != required_field {
                                        return false;
                                    }
                                }
                                true
                            })
                        })
                        .unwrap_or(false);
                    if !has_incoming {
                        let message = rule.message.clone().unwrap_or_else(|| {
                            format!(
                                "Node '{}' ({}) requires an incoming reference{}",
                                node.id,
                                node.kind,
                                if rule.from_types.is_empty() {
                                    String::new()
                                } else {
                                    format!(" from {}", rule.from_types.join(" or "))
                                }
                            )
                        });
                        gaps.push(CoverageGap {
                            rule,
                            diagnostic: coverage_diag(
                                rule,
                                node,
                                file_texts,
                                "REQUIRES_INCOMING",
                                rule.field.as_deref(),
                                message,
                            ),
                        });
                    }
                }
            }
        }
    }
}
