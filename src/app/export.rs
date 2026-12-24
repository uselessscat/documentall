//! Export scope: `export --jsonl|--html` over the versioned export contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::adapters::{fs_store, viewer_assets, workspace};
use crate::operations::export::{asset_url, build_export, declared_assets, media_type, to_jsonl};

use super::read::{load_for_read, ReadContext};
use super::{prepare_as_of, prepare_root, Outcome};

/// Assets up to this size are embedded in the offline HTML; larger ones are
/// copied next to it.
const MAX_EMBEDDED_ASSET_BYTES: usize = 256 * 1024;
/// Total budget of embedded assets.
const MAX_EMBEDDED_TOTAL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    /// Record array inside the uniform JSON envelope.
    Records,
    /// Raw JSONL, returned in `data.content` or written to `out`.
    Jsonl { out: Option<PathBuf> },
    /// Self-contained read-only viewer.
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

fn write_html(root: &Path, bundle: &ExportBundle, out: &Path) -> Result<Value, String> {
    let assets_dir = format!(
        "{}_assets",
        out.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "export".to_string())
    );
    let mut urls: BTreeMap<String, String> = BTreeMap::new();
    let mut copies: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut copied = Vec::new();
    let mut embedded = 0usize;
    for path in declared_assets(&bundle.context.project) {
        let Some(bytes) = workspace::read_under_root(root, &path) else {
            continue;
        };
        if bytes.len() <= MAX_EMBEDDED_ASSET_BYTES
            && embedded + bytes.len() <= MAX_EMBEDDED_TOTAL_BYTES
        {
            embedded += bytes.len();
            let uri = format!("data:{};base64,{}", media_type(&path), base64(&bytes));
            urls.insert(path, uri);
            continue;
        }
        // Declared paths may contain `..` segments that stay inside the project;
        // copies must stay inside the assets directory, so those are skipped.
        let Some(relative) = fs_store::safe_relative(&path) else {
            continue;
        };
        let directory = out.with_file_name(&assets_dir);
        copies.push((directory.join(&relative), bytes));
        let encoded = asset_url(&format!("{assets_dir}/{path}"));
        urls.insert(
            path.clone(),
            encoded.trim_start_matches("asset/").to_string(),
        );
        copied.push(path);
    }

    let urls = serde_json::to_string(&urls).map_err(|err| err.to_string())?;
    let html = fill_template(
        viewer_assets::OFFLINE_HTML,
        &viewer_assets::escape_inline_json(&bundle.jsonl),
        &viewer_assets::escape_inline_json(&urls),
    )?;
    fs_store::write_output(out, html.as_bytes())?;
    for (path, bytes) in &copies {
        fs_store::write_output(path, bytes)?;
    }
    Ok(written("html", out, html.len(), copied))
}

/// Fill both data slots without rescanning inserted data for slot names.
fn fill_template(template: &str, export: &str, assets: &str) -> Result<String, String> {
    let missing = || "The embedded offline viewer has no data slots".to_string();
    let (head, rest) = template
        .split_once(viewer_assets::EXPORT_SLOT)
        .ok_or_else(missing)?;
    let (middle, tail) = rest
        .split_once(viewer_assets::ASSETS_SLOT)
        .ok_or_else(missing)?;
    Ok([head, export, middle, assets, tail].concat())
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for position in 0..4 {
            if position <= chunk.len() {
                let index = (group >> (18 - 6 * position)) & 63;
                out.push(ALPHABET[index as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{base64, fill_template};

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected);
        }
    }

    #[test]
    fn template_data_is_not_rescanned_for_slots() {
        let html =
            fill_template("a__DALL_EXPORT__b__DALL_ASSETS__c", "__DALL_ASSETS__", "x").unwrap();
        assert_eq!(html, "a__DALL_ASSETS__bxc");
    }
}
