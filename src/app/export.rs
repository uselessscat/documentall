//! Export scope: `export`, as records or as a folder, over the export contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::adapters::{fs_store, viewer_assets};
use crate::operations::export::{asset_url, build_export, declared_assets, project_columns, to_jsonl, Record};
use crate::operations::filter::Filter;

use super::read::{load_for_read, ReadContext};
use super::{prepare_root, Outcome};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    /// Record array inside the uniform JSON envelope.
    Records,
    /// Raw JSONL, returned in `data.content` or written to `out`.
    Jsonl { out: Option<PathBuf> },
    /// Read-only static viewer folder; `None` names it after the project.
    Html { out: Option<PathBuf> },
}

/// Loaded project plus its export.
pub(super) struct ExportBundle {
    pub context: ReadContext,
    records: Vec<Record>,
}

impl ExportBundle {
    pub fn jsonl(&self) -> Result<String, String> {
        to_jsonl(&self.records).map_err(|err| format!("Could not serialize export: {err}"))
    }
}

/// Load, validate (with the read policy) and build the export.
pub(super) fn load_bundle(root: &Path, filter: &Filter) -> Result<ExportBundle, Outcome> {
    let context = load_for_read(root)?;
    let records = build_export(&context.project, &context.revision, &context.diagnostics, filter)
        .map_err(|diagnostics| Outcome::domain_failure(diagnostics, Some(context.revision.clone())))?;
    Ok(ExportBundle { context, records })
}

pub fn export(base_root: &Path, format: &ExportFormat, filter: &Filter) -> Outcome {
    export_selected(base_root, format, filter, &[])
}

pub fn export_selected(base_root: &Path, format: &ExportFormat, filter: &Filter, select: &[String]) -> Outcome {
    if matches!(format, ExportFormat::Html { .. }) && !filter.is_empty() {
        return Outcome::usage("--html writes the whole project: the filters are for the records");
    }
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    if !select.is_empty() {
        return project_nodes(&root, format, filter, select);
    }
    let bundle = match load_bundle(&root, filter) {
        Ok(bundle) => bundle,
        Err(outcome) => return outcome,
    };
    let data = match format {
        ExportFormat::Records => {
            serde_json::to_value(&bundle.records)
                .map(|records| json!({ "records": records }))
                .map_err(|err| format!("Could not serialize export: {err}"))
        }
        ExportFormat::Jsonl { out: None } => {
            bundle.jsonl().map(|jsonl| json!({ "content": jsonl }))
        }
        ExportFormat::Jsonl { out: Some(out) } => bundle.jsonl().and_then(|jsonl| {
            fs_store::write_output(out, jsonl.as_bytes())?;
            Ok(written("jsonl", out, jsonl.len(), Vec::new()))
        }),
        ExportFormat::Html { out } => write_html(&bundle, out.as_deref()),
    };
    match data {
        // Diagnostics already travel inside the export as records.
        Ok(data) => Outcome::success(data, Vec::new(), Some(bundle.context.revision)),
        Err(message) => Outcome::io(message),
    }
}

/// A projection is a stream of plain rows. Never advertise it as a complete
/// export to consumers such as the viewer.
fn project_nodes(root: &Path, format: &ExportFormat, filter: &Filter, select: &[String]) -> Outcome {
    let context = match load_for_read(root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    let project = &context.project;
    let kinds: Vec<_> = project.all_nodes().into_iter().map(|node| node.kind.as_str()).collect();
    if let Err(errors) = filter.check(&project.profile, &kinds) {
        return Outcome::domain_failure(errors, Some(context.revision));
    }
    let rows = match project_columns(project, filter, select) {
        Ok(rows) => rows,
        Err(diagnostic) => return Outcome::domain_failure(vec![diagnostic], Some(context.revision)),
    };
    let data = match format {
        ExportFormat::Records => json!({"records":rows}),
        ExportFormat::Jsonl { out } => {
            let mut text = String::new();
            for row in rows {
                text.push_str(&row.to_string());
                text.push('\n');
            }
            if let Some(out) = out {
                if let Err(message) = fs_store::write_output(out, text.as_bytes()) {
                    return Outcome::io(message);
                }
                written("jsonl", out, text.len(), Vec::new())
            } else {
                json!({"content":text})
            }
        }
        ExportFormat::Html { .. } => return Outcome::usage("--select cannot be used with --html"),
    };
    Outcome::success(data, context.diagnostics, Some(context.revision))
}

fn written(format: &str, out: &Path, bytes: usize, copied: Vec<String>) -> Value {
    json!({
        "format": format,
        "path": out.display().to_string(),
        "bytes": bytes,
        "copied_assets": copied,
    })
}

/// Explicit export folder. A trailing `.html`/`.htm` keeps the old shorthand
/// (`visor.html` -> folder `visor`).
fn export_folder(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".html") || name.ends_with(".htm") {
        out.with_extension("")
    } else {
        out.to_path_buf()
    }
}

/// The default export folder is named after the project in
/// `documentall.toml`; it must be a single safe path component.
fn project_folder(project: &str) -> Option<String> {
    let relative = fs_store::safe_relative(project)?;
    let mut components = relative.components();
    let std::path::Component::Normal(name) = components.next()? else {
        return None;
    };
    if components.next().is_some() {
        return None;
    }
    Some(name.to_str()?.to_string())
}

fn write_html(bundle: &ExportBundle, out: Option<&Path>) -> Result<Value, String> {
    let directory = match out {
        Some(out) => export_folder(out),
        None => {
            let project = &bundle.context.project.profile.project;
            let folder = project_folder(project).ok_or_else(|| {
                format!("Project name '{project}' cannot be used as the export folder name")
            })?;
            PathBuf::from(folder)
        }
    };
    let mut assets: Vec<(String, String, Vec<u8>)> = Vec::new();
    let project = &bundle.context.project;
    for (path, relative) in declared_assets(project) {
        let bytes = project.read_asset(&path).ok_or_else(|| format!("Could not read the asset '{path}'"))?;
        assets.push((path, relative, bytes));
    }
    // `assets/assets/` is avoided only when every file is in `assets/`: next to
    // others, `assets/x` and `x` would take the same place.
    let prefix = if assets.iter().all(|(_, relative, _)| relative.starts_with("assets/")) {
        "assets/"
    } else {
        ""
    };
    let mut urls: BTreeMap<String, String> = BTreeMap::new();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut copied = Vec::new();
    for (path, relative, bytes) in assets {
        let inside = &relative[prefix.len()..];
        let encoded = asset_url(inside);
        urls.insert(
            path.clone(),
            format!("assets/{}", encoded.trim_start_matches("asset/")),
        );
        files.insert(format!("assets/{inside}"), bytes);
        copied.push(path);
    }

    let jsonl = bundle.jsonl()?;
    let export_js = js_json(&jsonl)?;
    let assets_js = js_json(&serde_json::to_string(&urls).map_err(|err| err.to_string())?)?;
    let data = format!(
        "globalThis.__DALL_EXPORT__ = {export_js};\nglobalThis.__DALL_ASSETS__ = {assets_js};\n"
    );
    let html = viewer_assets::EXPORT_HTML;
    for (path, text) in [
        ("index.html", html),
        ("app.js", viewer_assets::APP_JS),
        ("app.css", viewer_assets::APP_CSS),
        // A page opened from `file://` cannot read this one: it is for `dall --from`
        // and other programs, and the viewer has the same in `data.js`.
        ("export.jsonl", &jsonl),
        ("data.js", &data),
    ] {
        files.insert(path.to_string(), text.as_bytes().to_vec());
    }
    fs_store::write_folder(&directory, &files)?;
    Ok(written("html", &directory.join("index.html"), html.len(), copied))
}

/// JSON text as a JavaScript string literal. `</script>` cannot close an
/// external file, but escaping line separators keeps it valid in any engine.
fn js_json(text: &str) -> Result<String, String> {
    serde_json::to_string(text)
        .map(|json| json.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"))
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{export_folder, js_json, project_folder};

    #[test]
    fn export_folder_uses_given_folder_or_html_stem() {
        assert_eq!(export_folder(Path::new("site")), Path::new("site"));
        assert_eq!(export_folder(Path::new("site/index.html")), Path::new("site/index"));
        assert_eq!(export_folder(Path::new("visor.html")), Path::new("visor"));
        assert_eq!(export_folder(Path::new("out/visor.htm")), Path::new("out/visor"));
    }

    #[test]
    fn project_folder_is_one_safe_component() {
        assert_eq!(project_folder("library").as_deref(), Some("library"));
        assert_eq!(project_folder("my docs").as_deref(), Some("my docs"));
        assert_eq!(project_folder(""), None);
        assert_eq!(project_folder(".."), None);
        assert_eq!(project_folder("a/b"), None);
        assert_eq!(project_folder("/abs"), None);
    }

    #[test]
    fn js_json_is_a_valid_string_literal() {
        assert_eq!(js_json("a\"b\nc").unwrap(), "\"a\\\"b\\nc\"");
        assert_eq!(js_json("x\u{2028}y").unwrap(), "\"x\\u2028y\"");
    }
}
