//! Viewer build embedded in the binary.
//!
//! `viewer/dist` is committed, so neither `cargo build` nor the runtime needs
//! Node. `offline.html` is the single-file variant used by `export --html`.

pub const INDEX_HTML: &str = include_str!("../../viewer/dist/index.html");
pub const APP_JS: &str = include_str!("../../viewer/dist/app.js");
pub const APP_CSS: &str = include_str!("../../viewer/dist/app.css");
pub const OFFLINE_HTML: &str = include_str!("../../viewer/dist/offline.html");

/// Slots of `offline.html` replaced with inline data.
pub const EXPORT_SLOT: &str = "__DALL_EXPORT__";
pub const ASSETS_SLOT: &str = "__DALL_ASSETS__";

/// Served viewer files as `(path, media type, content)`.
pub fn served_file(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "/app.js" => Some(("text/javascript; charset=utf-8", APP_JS)),
        "/app.css" => Some(("text/css; charset=utf-8", APP_CSS)),
        _ => None,
    }
}

/// Escape JSON for a non-executable inline `<script>`: `<` only occurs inside
/// JSON strings, where `\u003c` is equivalent and cannot close the element.
pub fn escape_inline_json(json: &str) -> String {
    json.replace('<', "\\u003c")
}
