mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::{export, node, records, TempDir, AS_OF};
use serde_json::{json, Value};

const FILE: &str = "requirements/FR-14.dall";

struct Server {
    child: Child,
    port: u16,
    token: Option<String>,
    url: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Response {
    status: u16,
    head: String,
    body: String,
}

impl Response {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
    fn code(&self) -> String {
        self.json()["diagnostics"][0]["code"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Server {
    fn start(root: &Path, edit: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dall"));
        command
            .arg("--root")
            .arg(root)
            .args(["--json", "view", "--no-open", "--as-of", AS_OF]);
        if edit {
            command.arg("--edit");
        }
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let data = serde_json::from_str::<Value>(&line).unwrap()["data"].clone();
        Self {
            child,
            port: data["port"].as_u64().unwrap() as u16,
            token: data["token"].as_str().map(str::to_string),
            url: data["url"].as_str().unwrap().to_string(),
        }
    }

    fn raw(&self, request: &[u8]) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        stream.write_all(request).unwrap();
        let mut bytes = Vec::new();
        // The server may reset the connection after rejecting a large body.
        let _ = stream.read_to_end(&mut bytes);
        let text = String::from_utf8(bytes).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").expect("an HTTP response");
        Response {
            status: head.split(' ').nth(1).unwrap().parse().unwrap(),
            head: head.to_ascii_lowercase(),
            body: body.to_string(),
        }
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Response {
        let mut request = format!(
            "{method} {path} HTTP/1.0\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !headers.iter().any(|(name, _)| *name == "Host") {
            request += &format!("Host: 127.0.0.1:{}\r\n", self.port);
        }
        for (name, value) in headers {
            request += &format!("{name}: {value}\r\n");
        }
        self.raw(format!("{request}\r\n{body}").as_bytes())
    }

    fn get(&self, path: &str) -> Response {
        self.send("GET", path, &[], "")
    }

    fn post(&self, path: &str, body: &Value) -> Response {
        let token = self.token.as_deref().unwrap_or("none");
        let headers = [
            ("X-Dall-Token", token),
            ("Content-Type", "application/json"),
        ];
        self.send("POST", path, &headers, &body.to_string())
    }
}

fn revision(project: &TempDir) -> String {
    records(&export(project.path()))[0]["revision"]
        .as_str()
        .unwrap()
        .to_string()
}

fn title_op(text: &str) -> Value {
    json!({ "op": "set", "id": "FR-14", "field": "title", "value": { "kind": "string", "text": text } })
}

#[test]
fn read_only_server_serves_the_viewer_and_the_export() {
    let project = TempDir::copy_of("examples/bank");
    let server = Server::start(project.path(), false);
    assert_eq!(server.url, format!("http://127.0.0.1:{}/", server.port));
    assert!(server.token.is_none());

    let index = server.get("/");
    assert_eq!(index.status, 200);
    for header in [
        "content-security-policy: default-src 'self'; script-src 'self'",
        "x-content-type-options: nosniff",
        "referrer-policy: same-origin",
        "cache-control: no-store",
    ] {
        assert!(
            index.head.contains(header),
            "{header} not in {}",
            index.head
        );
    }
    assert!(!index.head.contains("access-control-allow-origin"));
    assert_eq!(server.get("/app.js").status, 200);
    assert_eq!(server.get("/app.css").status, 200);
    assert_eq!(server.get("/api/session").json()["data"]["edit"], false);
    assert_eq!(server.get("/api/export").body, export(project.path()));
}

#[test]
fn read_only_server_has_no_write_routes() {
    let project = TempDir::copy_of("examples/bank");
    let before = project.read(FILE);
    let server = Server::start(project.path(), false);
    let body =
        json!({ "ops": [title_op("x")], "expect_revision": revision(&project), "dry_run": false });
    assert_eq!(server.post("/api/ops", &body).status, 404);
    assert_eq!(server.post("/api/ack", &body).status, 404);
    for method in ["PUT", "DELETE", "PATCH", "OPTIONS"] {
        assert_eq!(
            server.send(method, "/api/ops", &[], "").status,
            405,
            "{method}"
        );
    }
    assert_eq!(project.read(FILE), before);
}

#[test]
fn only_declared_assets_are_reachable() {
    let project = TempDir::copy_of("examples/demo");
    let server = Server::start(project.path(), false);
    let records = records(&export(project.path()));
    let url = records
        .iter()
        .filter_map(|r| r["assets"].as_array())
        .flatten()
        .find_map(|asset| asset["url"].as_str())
        .expect("the demo declares an asset");
    let asset = server.get(&format!("/{url}"));
    assert_eq!(asset.status, 200);
    assert!(asset.head.contains("sandbox"));
    for path in [
        "/asset/documentall.toml",
        "/asset/requirements/FR-14.dall",
        "/asset/../documentall.toml",
        "/asset/%2e%2e%2f%2e%2e%2fetc%2fpasswd",
        "/asset//etc/passwd",
        "/documentall.toml",
        "/../Cargo.toml",
    ] {
        assert_eq!(server.get(path).status, 404, "{path}");
    }
}

#[test]
fn foreign_hosts_are_rejected() {
    let project = TempDir::copy_of("examples/bank");
    let server = Server::start(project.path(), true);
    let foreign = server.send("GET", "/api/export", &[("Host", "evil.example")], "");
    assert_eq!(foreign.status, 403);
    let local = format!("localhost:{}", server.port);
    assert_eq!(server.send("GET", "/", &[("Host", &local)], "").status, 200);
}

#[test]
fn writes_require_token_origin_and_json() {
    let project = TempDir::copy_of("examples/bank");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let token = server.token.clone().unwrap();
    assert!(server.url.ends_with(&format!("#token={token}")));
    for path in ["/", "/api/session", "/api/export"] {
        let response = server.get(path);
        assert!(!response.body.contains(&token) && !response.head.contains(&token));
    }

    let body =
        json!({ "ops": [title_op("x")], "expect_revision": revision(&project), "dry_run": false })
            .to_string();
    let json_type = ("Content-Type", "application/json");
    let good = ("X-Dall-Token", token.as_str());
    let send = |headers: &[(&str, &str)]| server.send("POST", "/api/ops", headers, &body);
    assert_eq!(send(&[json_type]).code(), "E-HTTP-TOKEN");
    assert_eq!(send(&[json_type, ("X-Dall-Token", "bad")]).status, 403);
    let evil = send(&[json_type, good, ("Origin", "http://evil.example")]);
    assert_eq!(evil.code(), "E-HTTP-ORIGIN");
    assert_eq!(send(&[json_type, good, ("Origin", "null")]).status, 403);
    assert_eq!(send(&[good, ("Content-Type", "text/plain")]).status, 415);
    assert_eq!(project.read(FILE), before);

    let origin = format!("http://127.0.0.1:{}", server.port);
    assert_eq!(send(&[json_type, good, ("Origin", &origin)]).status, 200);
    assert!(project.read(FILE).contains("title: \"x\""));
}

#[test]
fn malformed_and_oversized_bodies_are_rejected() {
    let project = TempDir::copy_of("examples/bank");
    let server = Server::start(project.path(), true);
    let revision = revision(&project);
    for body in [
        json!({}),
        json!({ "ops": [], "expect_revision": revision, "dry_run": true }),
        json!({ "ops": [title_op("x")], "dry_run": true }),
        json!({ "ops": [title_op("x")], "expect_revision": revision, "dry_run": true, "extra": 1 }),
    ] {
        assert_eq!(server.post("/api/ops", &body).status, 400, "{body}");
    }
    let head = format!(
        "POST /api/ops HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 2000000\r\nConnection: close\r\n\r\n",
        server.port
    );
    assert_eq!(server.raw(head.as_bytes()).status, 413);
    // Still serving afterwards.
    assert_eq!(server.get("/api/session").status, 200);
}

#[test]
fn ops_preview_write_and_conflict() {
    let project = TempDir::copy_of("examples/bank");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let base = revision(&project);
    let body = |text: &str, dry_run: bool| json!({ "ops": [title_op(text)], "expect_revision": base, "dry_run": dry_run });

    let preview = server.post("/api/ops", &body("Preview", true));
    assert_eq!(preview.status, 200);
    assert!(preview.json()["data"]["diff"]
        .as_str()
        .unwrap()
        .contains("+  title: \"Preview\""));
    assert_eq!(project.read(FILE), before);

    let written = server.post("/api/ops", &body("Written", false));
    assert_eq!(written.status, 200);
    assert_eq!(written.json()["revision"], revision(&project).as_str());
    assert!(project.read(FILE).contains("title: \"Written\""));

    let conflict = server.post("/api/ops", &body("Late", false));
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.code(), "E-REVISION-CONFLICT");
    assert!(project.read(FILE).contains("title: \"Written\""));
}

#[test]
fn invalid_operations_keep_their_domain_codes() {
    let project = TempDir::copy_of("examples/bank");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let op = json!({ "op": "set", "id": "FR-14", "field": "derives_from", "value": { "kind": "ref", "id": "NOPE" } });
    let body = json!({ "ops": [op], "expect_revision": revision(&project), "dry_run": false });
    let rejected = server.post("/api/ops", &body);
    assert_eq!(rejected.status, 422);
    assert_eq!(rejected.json()["ok"], false);
    assert!(rejected.body.contains("\"E-REF-"), "{}", rejected.body);
    assert_eq!(project.read(FILE), before);
}

#[test]
fn acknowledgement_needs_the_hash_that_was_read() {
    let project = TempDir::copy_of("examples/bank");
    let server = Server::start(project.path(), true);
    let change = json!({ "ops": [title_op("New")], "expect_revision": revision(&project), "dry_run": false });
    assert_eq!(server.post("/api/ops", &change).status, 200);

    let state = records(&export(project.path()));
    let fr = node(&state, "FR-14");
    assert_eq!(fr["ack_status"], "stale", "writing never acknowledges");
    let target = |at: &Value| json!({ "targets": [{ "id": "FR-14", "at": at }], "expect_revision": state[0]["revision"], "dry_run": false });
    let wrong = server.post("/api/ack", &target(&fr["ack"]));
    assert_ne!(wrong.status, 200);
    assert_eq!(
        server.post("/api/ack", &target(&fr["subtree_hash"])).status,
        200
    );
    let state = records(&export(project.path()));
    assert_eq!(node(&state, "FR-14")["ack_status"], "ok");
}

#[test]
fn a_broken_model_is_reported_and_recovers() {
    let project = TempDir::copy_of("examples/bank");
    let server = Server::start(project.path(), false);
    let text = project.read(FILE);
    project.write(FILE, "bank::fr FR-14 {");
    let broken = server.get("/api/export");
    assert_ne!(broken.status, 200);
    assert_eq!(broken.json()["ok"], false);
    project.write(FILE, &text);
    assert_eq!(server.get("/api/export").status, 200);
}
