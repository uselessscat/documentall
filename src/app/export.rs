//! Export scope: `export --jsonl|--html` over the versioned export contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::adapters::{fs_store, viewer_assets, workspace};
use crate::operations::export::{asset_url, build_export, declared_assets, to_jsonl};

use super::read::{load_for_read, ReadContext};
use super::{prepare_as_of, prepare_root, Outcome};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    /// Record array inside the uniform JSON envelope.
    Records,
    /// Raw JSONL, returned in `data.content` or written to `out`.
    Jsonl { out: Option<PathBuf> },
    /// Read-only static viewer folder.
    Html { out: PathBuf },
}

/// Loaded project plus its serialized export.
pub(super) struct ExportBundle {
    pub context: ReadContext,
    pub jsonl: String,
}

/// Load, validate (with the read policy) and serialize the export.
pub(super) fn load_bundle(root: &Path, as_of: &str) -> Result<ExportBundle, Outcome> {
    let context = load_for_read(root, as_of)?;
    let jsonl = to_jsonl(&build_export(&context.project, as_of))
        .map_err(|err| Outcome::io(format!("Could not serialize export: {err}")))?;
    Ok(ExportBundle { context, jsonl })
}

pub fn export(base_root: &Path, format: &ExportFormat, raw_as_of: Option<&str>) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let bundle = match load_bundle(&root, &as_of) {
        Ok(bundle) => bundle,
        Err(outcome) => return outcome,
    };
    let data = match format {
        ExportFormat::Records => {
            serde_json::to_value(build_export(&bundle.context.project, &as_of))
                .map(|records| json!({ "records": records }))
                .map_err(|err| format!("Could not serialize export: {err}"))
        }
        ExportFormat::Jsonl { out: None } => Ok(json!({ "content": bundle.jsonl })),
        ExportFormat::Jsonl { out: Some(out) } => {
            fs_store::write_output(out, bundle.jsonl.as_bytes())
                .map(|()| written("jsonl", out, bundle.jsonl.len(), Vec::new()))
        }
        ExportFormat::Html { out } => write_html(&root, &bundle, out),
    };
    match data {
        // Diagnostics already travel inside the export as records.
        Ok(data) => Outcome::success(data, Vec::new(), Some(bundle.context.revision)),
        Err(message) => Outcome::io(message),
    }
}

fn written(format: &str, out: &Path, bytes: usize, copied: Vec<String>) -> Value {
    json!({
        "format": format,
        "path": out.display().to_string(),
        "bytes": bytes,
        "copied_assets": copied,
    })
}

/// Where a `--html PATH` export is written. A path ending in `.html`/`.htm`
/// keeps the old convenience (`visor.html` -> folder `visor`); `index.html`
/// itself is the entry point of its parent directory. Anything else is the
/// folder directly.
fn export_dir(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "index.html" || name == "index.htm" {
        match out.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        }
    } else if name.ends_with(".html") || name.ends_with(".htm") {
        out.with_extension("")
    } else {
        out.to_path_buf()
    }
}

fn write_html(root: &Path, bundle: &ExportBundle, out: &Path) -> Result<Value, String> {
    let directory = export_dir(out);
    let mut urls: BTreeMap<String, String> = BTreeMap::new();
    let mut copies: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut copied = Vec::new();
    for path in declared_assets(&bundle.context.project) {
        let Some(bytes) = workspace::read_under_root(root, &path) else {
            continue;
        };
        // Declared paths may contain `..` segments that stay inside the project;
        // copies must stay inside the export folder, so those are skipped.
        let Some(relative) = fs_store::safe_relative(&path) else {
            continue;
        };
        let relative = relative.to_string_lossy();
        let inside = relative.strip_prefix("assets/").unwrap_or(&relative);
        copies.push((directory.join("assets").join(inside), bytes));
        let encoded = asset_url(inside);
        urls.insert(
            path.clone(),
            format!("assets/{}", encoded.trim_start_matches("asset/")),
        );
        copied.push(path);
    }

    let export_js = js_json(&bundle.jsonl)?;
    let assets_js = js_json(&serde_json::to_string(&urls).map_err(|err| err.to_string())?)?;
    let data = format!(
        "globalThis.__DALL_EXPORT__ = {export_js};\nglobalThis.__DALL_ASSETS__ = {assets_js};\n"
    );
    let html = viewer_assets::EXPORT_HTML;
    let entry = directory.join("index.html");
    let files = [
        (entry.clone(), html),
        (directory.join("app.js"), viewer_assets::APP_JS),
        (directory.join("app.css"), viewer_assets::APP_CSS),
        (directory.join("data.js"), &data),
    ];
    for (path, text) in &files {
        fs_store::write_output(path, text.as_bytes())?;
    }
    for (path, bytes) in &copies {
        fs_store::write_output(path, bytes)?;
    }
    Ok(written("html", &entry, html.len(), copied))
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

    use super::{export_dir, js_json};

    #[test]
    fn export_dir_accepts_folders_and_html_names() {
        assert_eq!(export_dir(Path::new("site")), Path::new("site"));
        assert_eq!(export_dir(Path::new("site/index.html")), Path::new("site"));
        assert_eq!(export_dir(Path::new("visor.html")), Path::new("visor"));
        assert_eq!(export_dir(Path::new("out/visor.htm")), Path::new("out/visor"));
    }

    #[test]
    fn js_json_is_a_valid_string_literal() {
        assert_eq!(js_json("a\"b\nc").unwrap(), "\"a\\\"b\\nc\"");
        assert_eq!(js_json("x\u{2028}y").unwrap(), "\"x\\u2028y\"");
    }
}
