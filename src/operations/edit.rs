//! Surgical, span-based edit operations with in-memory validation before write.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use similar::TextDiff;

use crate::adapters::fs_store::write_all_atomic;
use crate::adapters::workspace::{load_project, LoadedFile, LoadedProject};
use crate::domain::model::{Diagnostic, Field, Node, Severity, Value};
use crate::domain::profile::Profile;
use crate::domain::syntax::parse_bytes;
use crate::operations::query::{impact_of, project_revision};
use crate::operations::validate::validate_project;

#[derive(Clone, Debug, Serialize)]
pub struct ApplyResult {
    pub dry_run: bool,
    pub changed_files: Vec<String>,
    pub diff: String,
    pub diagnostics: Vec<Diagnostic>,
    pub impact: Vec<JsonValue>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpsFile {
    ops: Vec<Op>,
    #[serde(default)]
    expect_revision: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    SetField {
        id: String,
        field: String,
        value: String,
        #[serde(default)]
        value_kind: Option<String>,
    },
    AddField {
        id: String,
        field: String,
        value: String,
        #[serde(default)]
        value_kind: Option<String>,
    },
    AddRef {
        id: String,
        field: String,
        target: String,
        #[serde(default)]
        role: Option<String>,
    },
    RemoveRef {
        id: String,
        field: String,
        target: String,
        #[serde(default)]
        role: Option<String>,
    },
    AddChild {
        id: String,
        child_text: String,
    },
}

impl Op {
    fn node_id(&self) -> &str {
        match self {
            Op::SetField { id, .. }
            | Op::AddField { id, .. }
            | Op::AddRef { id, .. }
            | Op::RemoveRef { id, .. }
            | Op::AddChild { id, .. } => id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueKind {
    String,
    Bare,
    Ref,
    Prose,
}

impl ValueKind {
    fn from_value(value: &Value) -> Self {
        match value {
            Value::String { .. } => ValueKind::String,
            Value::Bare { .. } => ValueKind::Bare,
            Value::Ref { .. } => ValueKind::Ref,
            Value::Prose { .. } => ValueKind::Prose,
        }
    }

    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "string" => Ok(ValueKind::String),
            "bare" => Ok(ValueKind::Bare),
            "ref" => Ok(ValueKind::Ref),
            "prose" => Ok(ValueKind::Prose),
            other => Err(format!(
                "invalid value_kind '{other}' (expected string, bare, ref or prose)"
            )),
        }
    }
}

struct WorkFile {
    path: String,
    original: String,
    text: String,
    root: Node,
}

fn apply_error(
    message: impl Into<String>,
    file: &str,
    id: Option<&str>,
    field: Option<&str>,
) -> Diagnostic {
    let mut diagnostic = Diagnostic::error("E-APPLY", message, file);
    if let Some(id) = id {
        diagnostic = diagnostic.on_node(id.to_string());
    }
    if let Some(field) = field {
        diagnostic = diagnostic.on_field(field.to_string());
    }
    diagnostic
}

fn is_id_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn is_bare_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'+' | b'-'))
}

fn render_string(value: &str) -> Result<String, String> {
    if value.contains('\n') || value.contains('\r') {
        return Err("string value cannot contain line breaks".to_string());
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
    out.push('"');
    Ok(out)
}

fn render_bare(value: &str) -> Result<String, String> {
    if !is_bare_token(value) {
        return Err(format!(
            "invalid bare value '{value}': expected [A-Za-z0-9_.:+-]+"
        ));
    }
    Ok(value.to_string())
}

fn render_ref_parts(id: &str, role: Option<&str>) -> Result<String, String> {
    if !is_id_token(id) {
        return Err(format!("invalid reference ID '{id}'"));
    }
    let mut out = format!("@{id}");
    if let Some(role) = role {
        if !is_id_token(role) {
            return Err(format!("invalid reference role '{role}'"));
        }
        out.push_str(" as ");
        out.push_str(role);
    }
    Ok(out)
}

fn parse_ref_text(value: &str) -> Result<(String, Option<String>), String> {
    let text = value.trim();
    if text.contains('\n') || text.contains('\r') {
        return Err("reference cannot contain line breaks".to_string());
    }
    let parts: Vec<&str> = text.split_whitespace().collect();
    let Some(first) = parts.first() else {
        return Err("empty reference".to_string());
    };
    let Some(id) = first.strip_prefix('@') else {
        return Err(format!(
            "invalid reference '{value}': must have the form @ID or @ID as role"
        ));
    };
    if !is_id_token(id) {
        return Err(format!("invalid reference ID '{id}'"));
    }
    match parts.as_slice() {
        [_] => Ok((id.to_string(), None)),
        [_, as_kw, role] if *as_kw == "as" => {
            if !is_id_token(role) {
                return Err(format!("invalid reference role '{role}'"));
            }
            Ok((id.to_string(), Some((*role).to_string())))
        }
        _ => Err(format!(
            "invalid reference '{value}': must have the form @ID or @ID as role"
        )),
    }
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Detect the dominant line ending of the original file: CRLF when CRLF
/// occurrences outnumber lone LF occurrences, otherwise LF.
fn detect_eol(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let total_lf = text.matches('\n').count();
    let lone_lf = total_lf.saturating_sub(crlf);
    if crlf > lone_lf {
        "\r\n"
    } else {
        "\n"
    }
}

fn render_prose_with_eol(value: &str, eol: &str) -> Result<String, String> {
    let normalized = normalize_newlines(value);
    let mut max_collision = 0usize;
    for line in normalized.split('\n') {
        let run = line.bytes().take_while(|b| *b == b'`').count();
        if run > 0 {
            let rest = &line[run..];
            if rest.chars().all(|c| c == ' ' || c == '\t') {
                max_collision = max_collision.max(run);
            }
        }
    }
    let fence_len = (max_collision + 1).max(3);
    let fence = "`".repeat(fence_len);
    let mut content = normalized;
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    let content = if eol == "\n" {
        content
    } else {
        content.replace('\n', eol)
    };
    Ok(format!("{fence}{eol}{content}{fence}"))
}

fn render_value(kind: ValueKind, value: &str, eol: &str) -> Result<String, String> {
    match kind {
        ValueKind::String => render_string(value),
        ValueKind::Bare => render_bare(value),
        ValueKind::Prose => render_prose_with_eol(value, eol),
        ValueKind::Ref => {
            let (id, role) = parse_ref_text(value)?;
            render_ref_parts(&id, role.as_deref())
        }
    }
}

fn line_start_of(text: &str, position: usize) -> usize {
    let end = position.min(text.len());
    match text[..end].rfind('\n') {
        Some(index) => index + 1,
        None => 0,
    }
}

fn after_line_end(text: &str, position: usize) -> usize {
    let start = position.min(text.len());
    match text[start..].find('\n') {
        Some(offset) => start + offset + 1,
        None => text.len(),
    }
}

fn node_indent(text: &str, node: &Node) -> String {
    if let Some(field) = node.fields.first() {
        let line_start = line_start_of(text, field.key_span.start);
        return text[line_start..field.key_span.start].to_string();
    }
    let line_start = line_start_of(text, node.span.start);
    let header_indent = &text[line_start..node.span.start];
    format!("{header_indent}  ")
}

fn field_insert_index(text: &str, node: &Node) -> usize {
    if let Some(last_field) = node.fields.last() {
        return after_line_end(text, last_field.span.end);
    }
    if let Some(first_child) = node.children.first() {
        return line_start_of(text, first_child.span.start);
    }
    let after_header = node.header_span.end.min(text.len());
    match text[after_header..].find('\n') {
        Some(offset) => after_header + offset + 1,
        None => text.len(),
    }
}

fn find_node(work: &[WorkFile], id: &str) -> Result<(usize, Node), Diagnostic> {
    for (idx, file) in work.iter().enumerate() {
        if let Some(node) = file.root.find(id) {
            return Ok((idx, node.clone()));
        }
    }
    Err(apply_error(
        format!("Node '{id}' does not exist"),
        "",
        Some(id),
        None,
    ))
}

fn commit_text(
    work: &mut [WorkFile],
    idx: usize,
    id: &str,
    field: Option<&str>,
    new_text: String,
) -> Result<(), Diagnostic> {
    let path = work[idx].path.clone();
    match parse_bytes(&path, new_text.as_bytes()) {
        Ok(root) => {
            work[idx].text = new_text;
            work[idx].root = root;
            Ok(())
        }
        Err(errors) => {
            let detail = errors
                .iter()
                .map(|d| d.message.clone())
                .collect::<Vec<_>>()
                .join("; ");
            Err(apply_error(
                format!("Operation on '{id}' produced invalid syntax: {detail}"),
                &path,
                Some(id),
                field,
            ))
        }
    }
}

fn insert_field_line(
    work: &mut Vec<WorkFile>,
    idx: usize,
    node: &Node,
    id: &str,
    field: &str,
    rendered: &str,
) -> Result<(), Diagnostic> {
    let eol = detect_eol(&work[idx].original);
    let text = &work[idx].text;
    let indent = node_indent(text, node);
    let insert_at = field_insert_index(text, node);
    if insert_at > text.len() || !text.is_char_boundary(insert_at) {
        return Err(apply_error(
            "Could not compute insertion point",
            &work[idx].path,
            Some(id),
            Some(field),
        ));
    }
    let line = format!("{indent}{field}: {rendered}{eol}");
    let mut new_text = String::with_capacity(text.len() + line.len());
    new_text.push_str(&text[..insert_at]);
    new_text.push_str(&line);
    new_text.push_str(&text[insert_at..]);
    commit_text(work, idx, id, Some(field), new_text)
}

fn apply_one(profile: &Profile, work: &mut Vec<WorkFile>, op: &Op) -> Result<(), Diagnostic> {
    match op {
        Op::SetField {
            id,
            field,
            value,
            value_kind,
        } => {
            let (idx, node) = find_node(work, id)?;
            let path = work[idx].path.clone();
            let eol = detect_eol(&work[idx].original);
            let field_def = profile
                .types
                .get(&node.kind)
                .and_then(|type_def| type_def.fields.get(field));
            match field_def {
                None => {
                    return Err(apply_error(
                        format!(
                            "Field '{}' does not exist in type '{}' of '{}'",
                            field, node.kind, id
                        ),
                        &path,
                        Some(id),
                        Some(field),
                    ));
                }
                Some(def) if def.many => {
                    return Err(apply_error(
                        format!(
                            "Field '{}' in '{}' is repeatable (many) and does not support set_field",
                            field, id
                        ),
                        &path,
                        Some(id),
                        Some(field),
                    ));
                }
                Some(_) => {}
            }
            let matching: Vec<&Field> = node.fields.iter().filter(|f| f.key == *field).collect();
            if matching.len() != 1 {
                return Err(apply_error(
                    format!(
                        "Field '{}' in '{}' must exist exactly once (found {} times)",
                        field,
                        id,
                        matching.len()
                    ),
                    &path,
                    Some(id),
                    Some(field),
                ));
            }
            let existing = matching[0];
            let kind = match value_kind {
                Some(raw) => ValueKind::parse(raw)
                    .map_err(|m| apply_error(m, &path, Some(id), Some(field)))?,
                None => ValueKind::from_value(&existing.value),
            };
            let rendered = render_value(kind, value, eol)
                .map_err(|m| apply_error(m, &path, Some(id), Some(field)))?;
            let text = &work[idx].text;
            let start = existing.value_span.start;
            let end = existing.value_span.end;
            if end > text.len()
                || start > end
                || !text.is_char_boundary(start)
                || !text.is_char_boundary(end)
            {
                return Err(apply_error(
                    "Invalid value span for replacement",
                    &path,
                    Some(id),
                    Some(field),
                ));
            }
            let mut new_text = String::with_capacity(text.len() + rendered.len());
            new_text.push_str(&text[..start]);
            new_text.push_str(&rendered);
            new_text.push_str(&text[end..]);
            commit_text(work, idx, id, Some(field), new_text)
        }
        Op::AddField {
            id,
            field,
            value,
            value_kind,
        } => {
            let (idx, node) = find_node(work, id)?;
            let path = work[idx].path.clone();
            let eol = detect_eol(&work[idx].original);
            let kind = match value_kind {
                Some(raw) => ValueKind::parse(raw)
                    .map_err(|m| apply_error(m, &path, Some(id), Some(field)))?,
                None => ValueKind::String,
            };
            let rendered = render_value(kind, value, eol)
                .map_err(|m| apply_error(m, &path, Some(id), Some(field)))?;
            insert_field_line(work, idx, &node, id, field, &rendered)
        }
        Op::AddRef {
            id,
            field,
            target,
            role,
        } => {
            let (idx, node) = find_node(work, id)?;
            let path = work[idx].path.clone();
            let rendered = render_ref_parts(target, role.as_deref())
                .map_err(|m| apply_error(m, &path, Some(id), Some(field)))?;
            insert_field_line(work, idx, &node, id, field, &rendered)
        }
        Op::RemoveRef {
            id,
            field,
            target,
            role,
        } => {
            let (idx, node) = find_node(work, id)?;
            let path = work[idx].path.clone();
            let expected_role = role.as_deref();
            let mut matches = Vec::new();
            for (field_idx, candidate) in node.fields.iter().enumerate() {
                if candidate.key != *field {
                    continue;
                }
                if let Value::Ref {
                    id: target_id,
                    role: candidate_role,
                } = &candidate.value
                {
                    if target_id != target {
                        continue;
                    }
                    let role_matches = match expected_role {
                        Some(expected) => candidate_role.as_deref() == Some(expected),
                        None => candidate_role.is_none(),
                    };
                    if role_matches {
                        matches.push(field_idx);
                    }
                }
            }
            if matches.len() != 1 {
                return Err(apply_error(
                    format!(
                        "remove_ref on '{}' field '{}' target @{} requires exactly one match (found {})",
                        id,
                        field,
                        target,
                        matches.len()
                    ),
                    &path,
                    Some(id),
                    Some(field),
                ));
            }
            let field_ref = &node.fields[matches[0]];
            let text = &work[idx].text;
            let line_start = line_start_of(text, field_ref.span.start);
            let line_end = after_line_end(text, field_ref.span.end);
            if line_start > line_end || line_end > text.len() {
                return Err(apply_error(
                    "Could not compute range of line to delete",
                    &path,
                    Some(id),
                    Some(field),
                ));
            }
            let mut new_text = String::with_capacity(text.len());
            new_text.push_str(&text[..line_start]);
            new_text.push_str(&text[line_end..]);
            commit_text(work, idx, id, Some(field), new_text)
        }
        Op::AddChild { id, child_text } => {
            let (idx, node) = find_node(work, id)?;
            let path = work[idx].path.clone();
            let eol = detect_eol(&work[idx].original);
            if child_text.trim().is_empty() {
                return Err(apply_error(
                    "child_text cannot be empty",
                    &path,
                    Some(id),
                    None,
                ));
            }
            let normalized_child = normalize_newlines(child_text);
            let converted_child = if eol == "\n" {
                normalized_child
            } else {
                normalized_child.replace('\n', eol)
            };
            let text = &work[idx].text;
            let Some(span_slice) = text.get(node.span.start..node.span.end) else {
                return Err(apply_error("Invalid node span", &path, Some(id), None));
            };
            let Some(relative_close) = span_slice.rfind('}') else {
                return Err(apply_error(
                    "Closing '}' of node was not found",
                    &path,
                    Some(id),
                    None,
                ));
            };
            let close_pos = node.span.start + relative_close;
            let line_start = line_start_of(text, close_pos);
            let prefix = &text[line_start..close_pos];
            let insert_at = if prefix.chars().all(|c| c == ' ' || c == '\t') {
                line_start
            } else {
                close_pos
            };
            let mut insertion = String::new();
            let at_line_start =
                insert_at == 0 || text.as_bytes().get(insert_at - 1).copied() == Some(b'\n');
            let starts_with_break =
                converted_child.starts_with('\n') || converted_child.starts_with("\r\n");
            if !at_line_start && !starts_with_break {
                insertion.push_str(eol);
            }
            insertion.push_str(&converted_child);
            if !insertion.ends_with('\n') {
                insertion.push_str(eol);
            }
            let mut new_text = String::with_capacity(text.len() + insertion.len());
            new_text.push_str(&text[..insert_at]);
            new_text.push_str(&insertion);
            new_text.push_str(&text[insert_at..]);
            commit_text(work, idx, id, None, new_text)
        }
    }
}

/// `similar` omits the `,1` count for single-line ranges, while documentall's
/// unified diff contract always renders explicit ranges (`-start,count`).
fn normalize_hunk_headers(diff: &str) -> String {
    let mut out = String::with_capacity(diff.len() + 16);
    for line in diff.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let parts: Vec<&str> = body.split_whitespace().collect();
        if body.starts_with("@@ ") && parts.len() == 4 && parts[3] == "@@" {
            let with_count = |range: &str| {
                if range.contains(',') {
                    range.to_string()
                } else {
                    format!("{range},1")
                }
            };
            out.push_str(&format!(
                "{} {} {} {}{newline}",
                parts[0],
                with_count(parts[1]),
                with_count(parts[2]),
                parts[3]
            ));
        } else {
            out.push_str(line);
        }
    }
    out
}

fn unified_diff(path: &str, old: &str, new: &str) -> String {
    let diff = TextDiff::from_lines(old, new);
    let old_header = format!("a/{path}");
    let new_header = format!("b/{path}");
    let mut unified = diff.unified_diff();
    unified.context_radius(3).header(&old_header, &new_header);
    normalize_hunk_headers(&unified.to_string())
}

pub fn apply_ops(
    root: &Path,
    ops_json: &str,
    write: bool,
    as_of: Option<&str>,
) -> Result<ApplyResult, Vec<Diagnostic>> {
    apply_ops_with_expect(root, ops_json, write, as_of, None)
}

pub fn apply_ops_with_expect(
    root: &Path,
    ops_json: &str,
    write: bool,
    as_of: Option<&str>,
    expected_revision: Option<&str>,
) -> Result<ApplyResult, Vec<Diagnostic>> {
    let parsed: OpsFile = match serde_json::from_str(ops_json) {
        Ok(parsed) => parsed,
        Err(err) => {
            return Err(vec![Diagnostic::error(
                "E-APPLY",
                format!("Invalid JSON operations: {err}"),
                "",
            )]);
        }
    };
    let project = load_project(root, as_of)?;
    let revision = project_revision(&project);
    let expectations: Vec<&str> = [expected_revision, parsed.expect_revision.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(expected) = expectations.iter().find(|expected| **expected != revision) {
        return Err(vec![Diagnostic::error(
            "E-REVISION-CONFLICT",
            format!(
                "expect_revision '{}' does not match current revision '{}'",
                expected, revision
            ),
            "",
        )]);
    }

    let mut work: Vec<WorkFile> = project
        .files
        .iter()
        .map(|file| WorkFile {
            path: file.path.clone(),
            original: file.bytes.clone(),
            text: file.bytes.clone(),
            root: file.root.clone(),
        })
        .collect();

    for op in &parsed.ops {
        apply_one(&project.profile, &mut work, op).map_err(|diagnostic| vec![diagnostic])?;
    }

    let candidate_files: Vec<LoadedFile> = project
        .files
        .iter()
        .zip(work.iter())
        .map(|(_, wf)| LoadedFile {
            path: wf.path.clone(),
            bytes: wf.text.clone(),
            root: wf.root.clone(),
        })
        .collect();
    let candidate = LoadedProject {
        root_dir: project.root_dir.clone(),
        profile: project.profile.clone(),
        files: candidate_files,
    };
    let diagnostics = validate_project(&candidate, as_of);
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(diagnostics);
    }

    let mut touched: BTreeSet<String> = BTreeSet::new();
    for op in &parsed.ops {
        touched.insert(op.node_id().to_string());
    }
    let mut impact_map: BTreeMap<String, JsonValue> = BTreeMap::new();
    for touched_id in &touched {
        if let Ok(value) = impact_of(&project, touched_id) {
            if let Some(dependents) = value.get("dependents").and_then(|v| v.as_array()) {
                for dep in dependents {
                    let Some(dep_id) = dep.get("id").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let replace = match impact_map.get(dep_id) {
                        None => true,
                        Some(existing) => {
                            let existing_key = (
                                existing["distance"].as_u64().unwrap_or(u64::MAX),
                                existing["via_field"].as_str().unwrap_or(""),
                                existing["via_role"].as_str().unwrap_or(""),
                            );
                            let candidate_key = (
                                dep["distance"].as_u64().unwrap_or(u64::MAX),
                                dep["via_field"].as_str().unwrap_or(""),
                                dep["via_role"].as_str().unwrap_or(""),
                            );
                            candidate_key < existing_key
                        }
                    };
                    if replace {
                        impact_map.insert(dep_id.to_string(), dep.clone());
                    }
                }
            }
        }
    }
    let mut impact: Vec<JsonValue> = impact_map.into_values().collect();
    impact.sort_by(|a, b| {
        let a_key = (
            a["distance"].as_u64().unwrap_or(0),
            a["id"].as_str().unwrap_or(""),
        );
        let b_key = (
            b["distance"].as_u64().unwrap_or(0),
            b["id"].as_str().unwrap_or(""),
        );
        a_key.cmp(&b_key)
    });

    let mut changed_files = Vec::new();
    let mut diff = String::new();
    for file in &work {
        if file.text != file.original {
            changed_files.push(file.path.clone());
            diff.push_str(&unified_diff(&file.path, &file.original, &file.text));
        }
    }

    if write && !changed_files.is_empty() {
        let mut writes: Vec<(String, &str)> = Vec::new();
        for relative in &changed_files {
            let file = work
                .iter()
                .find(|candidate| &candidate.path == relative)
                .expect("changed file present in work set");
            writes.push((relative.clone(), file.text.as_str()));
        }
        write_all_atomic(root, &writes).map_err(|diagnostic| vec![diagnostic])?;
    }

    Ok(ApplyResult {
        dry_run: !write,
        changed_files,
        diff,
        diagnostics,
        impact,
    })
}

#[cfg(test)]
mod tests {
    use super::unified_diff;

    #[test]
    fn unified_diff_keeps_explicit_ranges_and_context() {
        let diff = unified_diff("requirements/FR-1.dall", "a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(
            diff,
            "--- a/requirements/FR-1.dall\n+++ b/requirements/FR-1.dall\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n"
        );
    }

    #[test]
    fn unified_diff_handles_empty_side_and_single_line_ranges() {
        let diff = unified_diff("new.dall", "", "x\n");
        assert_eq!(
            diff,
            "--- a/new.dall\n+++ b/new.dall\n@@ -0,0 +1,1 @@\n+x\n"
        );
        assert_eq!(unified_diff("same.dall", "same\n", "same\n"), "");
    }

    #[test]
    fn unified_diff_marks_missing_newline_at_eof() {
        let diff = unified_diff("eof.dall", "a\nold", "a\nnew");
        assert_eq!(
            diff,
            "--- a/eof.dall\n+++ b/eof.dall\n@@ -1,2 +1,2 @@\n a\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn unified_diff_merges_close_hunks_and_splits_far_ones() {
        let old = (1..=12).map(|i| format!("line {i}\n")).collect::<String>();
        let mut close_new = old.replace("line 3\n", "line 3 changed\n");
        close_new = close_new.replace("line 7\n", "line 7 changed\n");
        let close = unified_diff("close.dall", &old, &close_new);
        assert_eq!(close.matches("@@ -").count(), 1, "{close}");

        let mut far_new = old.replace("line 1\n", "line 1 changed\n");
        far_new = far_new.replace("line 10\n", "line 10 changed\n");
        let far = unified_diff("far.dall", &old, &far_new);
        assert_eq!(far.matches("@@ -").count(), 2, "{far}");
    }
}
