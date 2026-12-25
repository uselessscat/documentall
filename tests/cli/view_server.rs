use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::common::{export, node, records, TempDir};
use serde_json::{json, Value};

const FILE: &str = "requirements/FR-07.dall";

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
            .args(["--json", "view", "--no-open"]);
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
    json!({ "op": "set", "id": "FR-07", "field": "title", "value": { "kind": "string", "text": text } })
}

/// An operation with the hash of its node as it is now.
fn seen(project: &TempDir, mut op: Value) -> Value {
    if op["op"] != "create" {
        let state = records(&export(project.path()));
        op["expect_hash"] = node(&state, op["id"].as_str().unwrap())["subtree_hash"].clone();
    }
    op
}

#[test]
fn read_only_server_serves_the_viewer_and_the_export() {
    let project = TempDir::copy_of("library");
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
    let project = TempDir::copy_of("library");
    let before = project.read(FILE);
    let server = Server::start(project.path(), false);
    let body =
        json!({ "ops": [seen(&project, title_op("x"))], "dry_run": false });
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
    let project = TempDir::copy_of("demo");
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
        "/asset/requirements/FR-07.dall",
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
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let foreign = server.send("GET", "/api/export", &[("Host", "evil.example")], "");
    assert_eq!(foreign.status, 403);
    let local = format!("localhost:{}", server.port);
    assert_eq!(server.send("GET", "/", &[("Host", &local)], "").status, 200);
}

#[test]
fn writes_require_token_origin_and_json() {
    let project = TempDir::copy_of("library");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let token = server.token.clone().unwrap();
    assert!(server.url.ends_with(&format!("#token={token}")));
    for path in ["/", "/api/session", "/api/export"] {
        let response = server.get(path);
        assert!(!response.body.contains(&token) && !response.head.contains(&token));
    }

    let body =
        json!({ "ops": [seen(&project, title_op("x"))], "dry_run": false })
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
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let revision = revision(&project);
    for body in [
        json!({}),
        json!({ "ops": [], "expect_revision": revision, "dry_run": true }),
        json!({ "ops": [seen(&project, title_op("x"))] }),
        json!({ "ops": [seen(&project, title_op("x"))], "dry_run": true, "extra": 1 }),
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
    let project = TempDir::copy_of("library");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let base = revision(&project);
    let read = seen(&project, title_op(""));
    let body = |text: &str, dry_run: bool| {
        let mut op = read.clone();
        op["value"]["text"] = json!(text);
        json!({ "ops": [op], "expect_revision": base, "dry_run": dry_run })
    };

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
    let project = TempDir::copy_of("library");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let op = json!({ "op": "add", "id": "FR-07", "field": "derives_from", "value": { "kind": "ref", "id": "NOPE" } });
    let body = json!({ "ops": [seen(&project, op)], "dry_run": false });
    let rejected = server.post("/api/ops", &body);
    assert_eq!(rejected.status, 422);
    assert_eq!(rejected.json()["ok"], false);
    assert!(rejected.body.contains("\"E-REF-"), "{}", rejected.body);
    assert_eq!(project.read(FILE), before);
}

#[test]
fn acknowledgement_needs_the_hash_that_was_read() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let change = json!({ "ops": [seen(&project, title_op("New"))], "dry_run": false });
    assert_eq!(server.post("/api/ops", &change).status, 200);

    let state = records(&export(project.path()));
    let fr = node(&state, "FR-07");
    assert_eq!(fr["ack_status"], "stale", "writing never acknowledges");
    let target = |at: &Value| json!({ "targets": [{ "id": "FR-07", "at": at }], "expect_revision": state[0]["revision"], "dry_run": false });
    let wrong = server.post("/api/ack", &target(&fr["ack"]));
    assert_ne!(wrong.status, 200);
    assert_eq!(
        server.post("/api/ack", &target(&fr["subtree_hash"])).status,
        200
    );
    let state = records(&export(project.path()));
    assert_eq!(node(&state, "FR-07")["ack_status"], "ok");
}

#[test]
fn a_mention_without_a_node_is_accepted_by_name() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let change = json!({ "ops": [seen(&project, title_op("By @someone"))], "dry_run": false });
    assert_eq!(server.post("/api/ops", &change).status, 200);
    let state = records(&export(project.path()));
    let fr = node(&state, "FR-07");
    assert_eq!(fr["unresolved"], json!(["someone"]));
    let mut body = json!({ "targets": [{ "id": "FR-07", "at": fr["subtree_hash"] }], "expect_revision": state[0]["revision"], "dry_run": false });
    let refused = server.post("/api/ack", &body);
    assert!(refused.status != 200 && refused.body.contains("E-ACK-UNRESOLVED"), "{}", refused.body);
    body["as_text"] = json!(["someone"]);
    assert_eq!(server.post("/api/ack", &body).status, 200);
    assert_eq!(node(&records(&export(project.path())), "FR-07")["unresolved"], Value::Null);
}

#[test]
fn a_broken_model_is_reported_and_recovers() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), false);
    let text = project.read(FILE);
    project.write(FILE, "library::fr FR-07 {");
    let broken = server.get("/api/export");
    assert_ne!(broken.status, 200);
    assert_eq!(broken.json()["ok"], false);
    project.write(FILE, &text);
    assert_eq!(server.get("/api/export").status, 200);
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key == name).then(|| value.trim())
        })
    }
    fn proposal(&self) -> String {
        assert_eq!(self.status, 200, "{}", self.body);
        self.json()["data"]["proposal_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Server {
    fn model(&self, etag: &str) -> Response {
        self.send("GET", "/api/model", &[("If-None-Match", etag)], "")
    }
    fn confirm(&self, id: &str) -> Response {
        self.post(&format!("/api/changes/{id}/confirm"), &json!({}))
    }
    fn preview(&self, project: &TempDir, op: Value) -> Response {
        let body = json!({ "ops": [seen(project, op)], "expect_revision": revision(project), "dry_run": true });
        self.post("/api/ops", &body)
    }
}

fn new_document(file: &str) -> Value {
    let fields = json!({
        "title": { "kind": "string", "text": "New" },
        "status": { "kind": "bare", "value": "active" },
    });
    json!({ "op": "create", "type": "_std::docs::legal", "id": "LEGAL-NEW", "file": file, "fields": fields })
}

fn apply(project: &TempDir, op: Value) {
    let ops = json!({ "ops": [op] }).to_string();
    project.write("ops.json", &ops);
    crate::common::dall_ok(project.path(), &["apply", "--write", "--ops", "ops.json"]);
    std::fs::remove_file(project.path().join("ops.json")).unwrap();
}

#[test]
fn the_model_is_read_from_disk_and_revalidated() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), false);
    let first = server.get("/api/model");
    assert_eq!(first.status, 200);
    assert_eq!(first.body, export(project.path()));
    assert_eq!(first.header("x-dall-revision"), Some(&*revision(&project)));
    let etag = first.header("etag").unwrap().to_string();
    assert!(!revision(&project).contains(etag.trim_matches('"')));

    for header in [etag.clone(), format!("W/{etag}"), format!("\"x\", {etag}")] {
        let same = server.model(&header);
        assert_eq!((same.status, same.body.as_str()), (304, ""), "{header}");
        assert_eq!(same.header("etag"), Some(&*etag));
    }
    assert_eq!(server.model("\"other\"").status, 200);

    // Modified, added and removed by other programs.
    apply(&project, title_op("Elsewhere"));
    let changed = server.model(&etag);
    assert_eq!(changed.status, 200);
    assert!(changed.body.contains("Elsewhere"));
    let etag = changed.header("etag").unwrap().to_string();
    let create = new_document("legal/LEGAL-NEW.dall");
    apply(&project, create);
    let added = server.model(&etag);
    assert!(added.body.contains("LEGAL-NEW"));
    std::fs::remove_file(project.path().join("legal/LEGAL-NEW.dall")).unwrap();
    assert_eq!(server.model(added.header("etag").unwrap()).status, 200);
    // Back to what the client had before: the same content, the same tag.
    assert_eq!(server.model(&etag).status, 304);

    let text = project.read(FILE);
    project.write(FILE, "library::fr FR-07 {");
    let broken = server.model(&etag);
    assert_eq!(broken.json()["ok"], false);
    project.write(FILE, &text);
    assert_eq!(server.model(&etag).status, 304);
}

#[test]
fn a_creation_is_written_exactly_as_previewed() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let before = export(project.path());
    let op = new_document("legal/new/LEGAL-NEW.dall");
    let preview = server.preview(&project, op);
    let id = preview.proposal();
    // Previewing, and leaving it there, changes nothing.
    assert_eq!(export(project.path()), before);
    assert!(!project.path().join("legal/new").exists());

    let written = server.confirm(&id);
    assert_eq!(written.status, 200, "{}", written.body);
    let (shown, data) = (
        preview.json()["data"].clone(),
        written.json()["data"].clone(),
    );
    assert_eq!(data["dry_run"], false);
    assert_eq!(data["diff"], shown["diff"]);
    assert_eq!(written.json()["revision"], revision(&project).as_str());
    let previewed: String = shown["diff"]
        .as_str()
        .unwrap()
        .lines()
        .skip(3)
        .map(|line| format!("{}\n", line.strip_prefix('+').unwrap()))
        .collect();
    assert!(previewed.contains("_nid: n_"));
    assert_eq!(project.read("legal/new/LEGAL-NEW.dall"), previewed);
}

#[test]
fn repeating_a_confirmation_never_writes_again() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let id = server.preview(&project, title_op("Mine")).proposal();
    let first = server.confirm(&id);
    assert_eq!(first.status, 200);
    apply(&project, title_op("Later"));
    let again = server.confirm(&id);
    assert_eq!((again.status, &again.body), (200, &first.body));
    assert!(project.read(FILE).contains("title: \"Later\""));
}

#[test]
fn a_stale_proposal_is_rejected_for_good() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let original = project.read(FILE);
    let other = "legal/LEGAL-LOAN.dall";
    let text = project.read(other);

    // Any file of the project counts, not only the ones to be written.
    let id = server.preview(&project, title_op("Mine")).proposal();
    project.write(other, &format!("{text}\n"));
    let conflict = server.confirm(&id);
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.code(), "E-REVISION-CONFLICT");
    // Not even if the project returns to the revision that was previewed.
    project.write(other, &text);
    assert_eq!(server.confirm(&id).status, 409);
    assert_eq!(project.read(FILE), original);

    // A project that does not load at that moment is a conflict as well.
    let id = server.preview(&project, title_op("Mine")).proposal();
    project.write(other, "legal {");
    let broken = server.confirm(&id);
    assert_eq!(
        (broken.status, broken.code().as_str()),
        (409, "E-REVISION-CONFLICT")
    );
    assert_eq!(project.read(FILE), original);
}

#[test]
fn confirming_has_the_protections_of_every_write() {
    let project = TempDir::copy_of("library");
    let before = project.read(FILE);
    let server = Server::start(project.path(), true);
    let id = server.preview(&project, title_op("Mine")).proposal();
    let path = format!("/api/changes/{id}/confirm");
    let token = server.token.clone().unwrap();
    let good = ("X-Dall-Token", token.as_str());
    let json_type = ("Content-Type", "application/json");
    let send = |headers: &[(&str, &str)], body| server.send("POST", &path, headers, body).status;
    assert_eq!(send(&[json_type], "{}"), 403);
    assert_eq!(
        send(&[json_type, good, ("Origin", "http://evil.example")], "{}"),
        403
    );
    assert_eq!(send(&[good], "{}"), 415);
    assert_eq!(send(&[json_type, good], "{\"ops\":[]}"), 400);
    assert_eq!(server.get(&path).status, 404);
    assert_eq!(project.read(FILE), before);

    let gone = server.confirm("0000");
    assert_eq!(
        (gone.status, gone.code().as_str()),
        (410, "E-PROPOSAL-GONE")
    );
    // Proposals belong to one run of the server.
    let restarted = Server::start(project.path(), true);
    assert_eq!(restarted.confirm(&id).status, 410);
    assert_eq!(
        Server::start(project.path(), false).confirm(&id).status,
        404
    );
    assert_eq!(project.read(FILE), before);
    assert_eq!(server.confirm(&id).status, 200);
}

#[test]
fn deletions_and_acknowledgements_are_confirmed_too() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let id = server.preview(&project, title_op("New")).proposal();
    assert_eq!(server.confirm(&id).status, 200);

    let state = records(&export(project.path()));
    let ack = |at: &Value, base: &Value| {
        let body = json!({ "targets": [{ "id": "FR-07", "at": at }], "expect_revision": base, "dry_run": true });
        server.post("/api/ack", &body)
    };
    let fr = node(&state, "FR-07");
    assert_ne!(ack(&fr["ack"], &state[0]["revision"]).status, 200);
    assert_eq!(ack(&fr["subtree_hash"], &json!("sha256:old")).status, 409);
    let id = ack(&fr["subtree_hash"], &state[0]["revision"]).proposal();
    assert_eq!(
        node(&records(&export(project.path())), "FR-07")["ack_status"],
        "stale"
    );
    let written = server.confirm(&id);
    assert_eq!(written.json()["revision"], revision(&project).as_str());
    assert_eq!(
        node(&records(&export(project.path())), "FR-07")["ack_status"],
        "ok"
    );

    apply(&project, new_document("legal/LEGAL-NEW.dall"));
    let id = server
        .preview(&project, json!({ "op": "delete", "id": "LEGAL-NEW" }))
        .proposal();
    assert!(project.path().join("legal/LEGAL-NEW.dall").exists());
    assert_eq!(server.confirm(&id).status, 200);
    assert!(!project.path().join("legal/LEGAL-NEW.dall").exists());
}

#[test]
fn the_viewer_always_says_what_it_read() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let before = export(project.path());
    let write = |ops: Value| server.post("/api/ops", &json!({ "ops": ops, "dry_run": false }));
    let text = json!({ "kind": "string", "text": "x" });
    for op in [
        json!({ "op": "set", "id": "FR-07", "field": "title", "value": text }),
        json!({ "op": "add", "id": "FR-07", "field": "tags", "value": text }),
        json!({ "op": "remove", "id": "FR-07", "field": "title" }),
        json!({ "op": "move", "id": "AC-LOAN-2", "parent": "FR-07", "position": "start" }),
        json!({ "op": "rename", "id": "FR-07", "new_id": "FR-08" }),
        json!({ "op": "flag", "id": "FR-07", "flag": "suspicious" }),
        json!({ "op": "delete", "id": "AC-LOAN-2" }),
    ] {
        // The revision does not stand in for it, and previews need it too.
        for dry_run in [true, false] {
            let body = json!({ "ops": [op], "expect_revision": revision(&project), "dry_run": dry_run });
            let refused = server.post("/api/ops", &body);
            assert_eq!((refused.status, refused.code().as_str()), (400, "E-HTTP-BODY"), "{op}");
            assert!(refused.body.contains("expect_hash"), "{}", refused.body);
        }
    }
    assert_eq!(export(project.path()), before);

    // Nobody could read what the batch itself creates.
    let title = json!({ "op": "set", "id": "LEGAL-NEW", "field": "title", "value": text });
    let created = write(json!([new_document("legal/LEGAL-NEW.dall"), title]));
    assert_eq!(created.status, 200, "{}", created.body);
}

#[test]
fn a_direct_write_only_minds_the_nodes_that_it_changes() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let state = records(&export(project.path()));
    let mut mine = title_op("Mine");
    mine["expect_hash"] = node(&state, "FR-07")["local_hash"].clone();
    let write = || server.post("/api/ops", &json!({ "ops": [mine], "dry_run": false }));

    // Somebody else, in another document.
    apply(&project, new_document("legal/LEGAL-NEW.dall"));
    let written = write();
    assert_eq!(written.status, 200, "{}", written.body);
    assert_eq!(written.json()["revision"], revision(&project).as_str());

    // Somebody else, in the same node.
    apply(&project, title_op("Theirs"));
    let conflict = write();
    assert_eq!((conflict.status, conflict.code().as_str()), (409, "E-HASH-CONFLICT"));
    assert_eq!(conflict.json()["revision"], revision(&project).as_str());
    assert!(project.read(FILE).contains("title: \"Theirs\""));
}

#[cfg(unix)]
#[test]
fn a_busy_project_is_not_a_conflict() {
    let project = TempDir::copy_of("library");
    let server = Server::start(project.path(), true);
    let id = server.preview(&project, title_op("Mine")).proposal();
    let writing = std::fs::File::open(project.path()).unwrap();
    writing.lock().unwrap();
    let busy = server.confirm(&id);
    assert_eq!((busy.status, busy.code().as_str()), (503, "E-PROJECT-BUSY"));
    drop(writing);
    // The preview is not spent.
    assert_eq!(server.confirm(&id).status, 200);
}
