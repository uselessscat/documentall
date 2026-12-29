//! Viewer build embedded in the binary.
//!
//! Git ignores `viewer/dist`: `just build-viewer` writes it before `cargo build`.
//! The published crate has it, so installing `dall` does not need Node.
//!
//! `export --html` writes a folder with the same HTML, JS and CSS as
//! `dall view`, plus a `data.js` file and the declared assets.

pub const INDEX_HTML: &str = include_str!("../../viewer/dist/index.html");
pub const APP_JS: &str = include_str!("../../viewer/dist/app.js");
pub const APP_CSS: &str = include_str!("../../viewer/dist/app.css");

/// HTML entry point of a static export. Scripts are classic (not modules) so
/// the folder opens directly from `file://`, where module scripts are blocked.
pub const EXPORT_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta
      http-equiv="Content-Security-Policy"
      content="default-src 'none'; connect-src 'none'; script-src 'self' file:; style-src 'self' file:; img-src 'self' data: file:; worker-src blob:; base-uri 'none'; form-action 'none'"
    />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <link rel="icon" href="data:," />
    <link rel="stylesheet" href="./app.css" />
    <link rel="alternate" type="application/jsonl" href="./export.jsonl" />
    <title>documentall</title>
    <script defer src="./data.js"></script>
    <script defer src="./app.js"></script>
  </head>
  <body>
    <div id="app"></div>
  </body>
</html>
"#;

/// Served viewer files as `(path, media type, content)`.
pub fn served_file(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "/app.js" => Some(("text/javascript; charset=utf-8", APP_JS)),
        "/app.css" => Some(("text/css; charset=utf-8", APP_CSS)),
        _ => None,
    }
}
