//! View scope: the local viewer server (`view`, `view --edit`).
//!
//! The viewer is a consumer of the export. Reads serve the embedded
//! build, `/api/export` and `/api/model` (the same export, cheap to poll);
//! writes exist only with `--edit` and are limited to the semantic operations
//! of `apply` and to `ack`, both executed by the engine.
//!
//! A change is written at once or, as a dry run, kept as a proposal:
//! `/api/changes/{id}/confirm` writes the bytes that were previewed, only over
//! the revision they were computed from.
//!
//! Every write requires the per-run token, a same-origin request, JSON and, for
//! each node that it changes, the hash of the node that the client is looking
//! at. Agents may be editing the rest of the project at the same time.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::adapters::fs_store::{E_PROJECT_BUSY, E_REVISION_CONFLICT};
use crate::adapters::http::{self, HttpRequest, HttpResponse, LoopbackServer};
use crate::adapters::{viewer_assets, workspace};
use crate::contract::{envelope, with_omitted};
use crate::domain::model::Diagnostic;
use crate::domain::profile::CONFIG_FILE;
use crate::operations::change::current_revision;
use crate::operations::edit::{Scope, E_HASH_CONFLICT};
use crate::operations::export::{declared_assets, media_type};
use crate::operations::filter::Filter;

use super::ack::{self, AckRequest};
use super::edit::prepare_text;
use super::export::load_bundle;
use super::proposals::{run, turn, Prepared, Proposals, State};
use super::{prepare_root, ExitClass, Outcome};

/// Maximum number of operations or acknowledgements per request.
const MAX_BATCH: usize = 500;

#[derive(Clone, Debug, Default)]
pub struct ViewRequest {
    pub port: u16,
    pub edit: bool,
}

/// Address of a server that is ready to accept requests.
#[derive(Clone, Debug)]
pub struct ViewStarted {
    pub port: u16,
    pub edit: bool,
    /// URL to open. In edit mode the token travels in the fragment, which is
    /// never sent to the server nor exposed by any response.
    pub url: String,
    pub token: Option<String>,
}

/// Start the server, report its address through `started` and serve until the
/// process is interrupted. Only returns on failure.
pub fn view(
    base_root: &Path,
    request: &ViewRequest,
    started: impl FnOnce(&ViewStarted),
) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    if !root.join(CONFIG_FILE).is_file() {
        return Outcome::io(format!("{CONFIG_FILE} not found in {}", root.display()));
    }
    let token = if request.edit {
        let mut bytes = [0u8; 32];
        if let Err(err) = getrandom::fill(&mut bytes) {
            return Outcome::io(format!("Could not generate the session token: {err}"));
        }
        Some(hex::encode(bytes))
    } else {
        None
    };
    let server = match LoopbackServer::bind(request.port) {
        Ok(server) => server,
        Err(message) => return Outcome::io(message),
    };
    let base = format!("http://127.0.0.1:{}/", server.port());
    started(&ViewStarted {
        port: server.port(),
        edit: request.edit,
        url: match &token {
            Some(token) => format!("{base}#token={token}"),
            None => base,
        },
        token: token.clone(),
    });
    let session = Session {
        root,
        token,
        proposals: RefCell::default(),
    };
    let message = server
        .serve(|request| session.handle(request, |authority| server.is_local_authority(authority)));
    Outcome::io(message)
}

struct Session {
    root: PathBuf,
    /// Present only in edit mode; without it no mutating route exists.
    token: Option<String>,
    /// Requests are handled one at a time, so this is never borrowed twice.
    proposals: RefCell<Proposals>,
}

/// Confirming takes no parameters: everything was decided in the preview.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmBody {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpsBody {
    ops: Vec<Value>,
    /// To ask also that nothing else changed.
    #[serde(default)]
    expect_revision: Option<String>,
    dry_run: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AckBody {
    targets: Vec<AckTarget>,
    #[serde(default)]
    as_text: Vec<String>,
    #[serde(default)]
    expect_revision: Option<String>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AckTarget {
    id: String,
    at: String,
}

fn failure(status: u16, code: &str, message: impl Into<String>) -> HttpResponse {
    let diagnostics = [Diagnostic::error(code, message, "")];
    json_response(status, &envelope(false, Value::Null, &diagnostics, None))
}

fn json_response(status: u16, value: &Value) -> HttpResponse {
    HttpResponse::new(status, "application/json", value.to_string())
}

/// Domain rejections keep their stable codes in the envelope.
fn outcome_response(outcome: Outcome) -> HttpResponse {
    let status = if outcome.ok {
        200
    } else if is_conflict(&outcome) {
        409
    } else if outcome.diagnostics.iter().any(|diagnostic| diagnostic.code == E_PROJECT_BUSY) {
        503
    } else if outcome.exit == ExitClass::UsageOrIo {
        500
    } else {
        422
    };
    json_response(
        status,
        &with_omitted(
            envelope(outcome.ok, outcome.data, &outcome.diagnostics, outcome.revision.as_deref()),
            &outcome.omitted,
        ),
    )
}

fn is_conflict(outcome: &Outcome) -> bool {
    outcome
        .diagnostics
        .iter()
        .any(|diagnostic| [E_REVISION_CONFLICT, E_HASH_CONFLICT].contains(&diagnostic.code.as_str()))
}

/// ID of the first node that a batch changes without the hash that was read.
/// Those that the batch itself creates or renames were never read.
fn without_hash(ops: &[Value]) -> Option<&str> {
    let mut own: Vec<&str> = Vec::new();
    for op in ops {
        let id = op["id"].as_str().unwrap_or_default();
        match op["op"].as_str() {
            Some("create") => own.push(id),
            _ if own.contains(&id) || op["expect_hash"].is_string() => {}
            _ => return Some(id),
        }
        own.extend(op["new_id"].as_str());
    }
    None
}

/// `If-None-Match` uses the weak comparison and accepts a list or `*`.
fn matches_etag(header: &str, etag: &str) -> bool {
    header.split(',').map(str::trim).any(|candidate| {
        candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == etag
    })
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

impl Session {
    fn handle(&self, request: &HttpRequest, is_local: impl Fn(&str) -> bool) -> HttpResponse {
        match request.method.as_str() {
            "GET" => self.handle_get(request),
            "POST" => self.handle_post(request, is_local),
            _ => failure(405, "E-HTTP-METHOD", "method not allowed")
                .with_header("Allow", "GET, POST"),
        }
    }

    fn handle_get(&self, request: &HttpRequest) -> HttpResponse {
        if let Some((content_type, content)) = viewer_assets::served_file(&request.path) {
            return HttpResponse::new(200, content_type, content);
        }
        match request.path.as_str() {
            "/api/session" => json_response(
                200,
                &envelope(true, json!({ "edit": self.token.is_some() }), &[], None),
            ),
            "/api/export" => self.export(),
            "/api/model" => self.model(request.header("if-none-match")),
            path => match path.strip_prefix("/asset/") {
                Some(raw) => self.asset(raw),
                None => failure(404, "E-HTTP-NOT-FOUND", "unknown route"),
            },
        }
    }

    fn export(&self) -> HttpResponse {
        match load_bundle(&self.root, &Filter::default()) {
            Ok(bundle) => match bundle.jsonl() {
                Ok(jsonl) => HttpResponse::new(200, "application/x-ndjson", jsonl)
                    .with_header("X-Dall-Revision", bundle.context.revision),
                Err(message) => outcome_response(Outcome::io(message)),
            },
            Err(outcome) => outcome_response(outcome),
        }
    }

    /// The export read from disk now. Its `ETag` identifies the content of the
    /// response, which also depends on the evaluation date; the revision only
    /// identifies the files and is what writes are checked against.
    fn model(&self, if_none_match: Option<&str>) -> HttpResponse {
        let mut response = self.export();
        if response.status != 200 {
            return response;
        }
        let etag = format!("\"{}\"", hex::encode(Sha256::digest(&response.body)));
        if if_none_match.is_some_and(|header| matches_etag(header, &etag)) {
            response.status = 304;
            response.body = Vec::new();
        }
        response.with_header("ETag", etag)
    }

    /// Serve a project file only when some asset field names it.
    fn asset(&self, raw: &str) -> HttpResponse {
        let not_found = || failure(404, "E-HTTP-NOT-FOUND", "unknown asset");
        let Some(path) = http::percent_decode(raw) else {
            return not_found();
        };
        let Ok(project) = workspace::load_project(&self.root) else {
            return not_found();
        };
        if !declared_assets(&project).values().any(|file| *file == path) {
            return not_found();
        }
        match project.read_asset(&path) {
            // Project files are untrusted content: never let one run script on
            // the origin that can reach the write API.
            Some(bytes) => HttpResponse::new(200, media_type(&path), bytes).with_header(
                "Content-Security-Policy",
                "default-src 'none'; style-src 'unsafe-inline'; sandbox",
            ),
            None => not_found(),
        }
    }

    fn handle_post(&self, request: &HttpRequest, is_local: impl Fn(&str) -> bool) -> HttpResponse {
        let Some(token) = &self.token else {
            return failure(
                404,
                "E-HTTP-NOT-FOUND",
                "read-only viewer: start it with `dall view --edit` to allow changes",
            );
        };
        let origin = request.header("origin").or(request.header("referer"));
        if let Some(origin) = origin {
            let authority = origin
                .strip_prefix("http://")
                .and_then(|rest| rest.split('/').next());
            if !authority.is_some_and(is_local) {
                return failure(403, "E-HTTP-ORIGIN", "cross-origin request rejected");
            }
        }
        if !request
            .header("x-dall-token")
            .is_some_and(|given| constant_time_eq(given, token))
        {
            return failure(403, "E-HTTP-TOKEN", "missing or invalid X-Dall-Token");
        }
        let content_type = request.header("content-type").unwrap_or("");
        let media = content_type.split(';').next().unwrap_or("").trim();
        if !media.eq_ignore_ascii_case("application/json") {
            return failure(415, "E-HTTP-CONTENT-TYPE", "expected application/json");
        }
        match request.path.as_str() {
            "/api/ops" => match serde_json::from_slice::<OpsBody>(&request.body) {
                Ok(body) => self.ops(body),
                Err(err) => failure(400, "E-HTTP-BODY", format!("invalid request body: {err}")),
            },
            "/api/ack" => match serde_json::from_slice::<AckBody>(&request.body) {
                Ok(body) => self.ack(body),
                Err(err) => failure(400, "E-HTTP-BODY", format!("invalid request body: {err}")),
            },
            path => match path
                .strip_prefix("/api/changes/")
                .and_then(|rest| rest.strip_suffix("/confirm"))
            {
                Some(id) => match serde_json::from_slice::<ConfirmBody>(&request.body) {
                    Ok(ConfirmBody {}) => self.confirm(id),
                    Err(err) => failure(400, "E-HTTP-BODY", format!("invalid request body: {err}")),
                },
                None => failure(404, "E-HTTP-NOT-FOUND", "unknown route"),
            },
        }
    }

    /// Validate a change and keep it for confirmation or write it now.
    fn answer(
        &self,
        dry_run: bool,
        prepare: impl FnOnce() -> Result<Prepared, Outcome>,
    ) -> HttpResponse {
        let prepared = match run(&self.root, !dry_run, prepare) {
            Ok(prepared) => prepared,
            Err(outcome) => return outcome_response(outcome),
        };
        let mut outcome = prepared.outcome.clone();
        if !dry_run {
            return outcome_response(outcome);
        }
        match self.proposals.borrow_mut().add(prepared, Instant::now()) {
            Ok(id) => outcome.data["proposal_id"] = json!(id),
            Err(message) => return outcome_response(Outcome::io(message)),
        }
        outcome_response(outcome)
    }

    /// Write a previewed change exactly as it was shown.
    fn confirm(&self, id: &str) -> HttpResponse {
        let mut proposals = self.proposals.borrow_mut();
        let outcome = match proposals.get(id, Instant::now()) {
            None => return failure(
                410,
                "E-PROPOSAL-GONE",
                "this preview is no longer available (it expired or the server was restarted); \
                     check the current state before trying again",
            ),
            Some(State::Settled(outcome)) => return outcome_response(outcome.clone()),
            Some(State::Pending(prepared)) => match turn(&self.root) {
                Ok(lock) => prepared.write(&self.root, &lock),
                Err(outcome) => outcome,
            },
        };
        // Any other failure was rolled back and may be confirmed again.
        if outcome.ok || is_conflict(&outcome) {
            proposals.settle(id, outcome.clone(), Instant::now());
        }
        outcome_response(outcome)
    }

    fn ops(&self, body: OpsBody) -> HttpResponse {
        if body.ops.is_empty() || body.ops.len() > MAX_BATCH {
            return failure(
                400,
                "E-HTTP-BODY",
                format!("expected between 1 and {MAX_BATCH} operations"),
            );
        }
        if let Some(id) = without_hash(&body.ops) {
            return failure(
                400,
                "E-HTTP-BODY",
                format!("the operation on '{id}' needs 'expect_hash', the hash of the node that was read"),
            );
        }
        let ops = json!({ "ops": body.ops }).to_string();
        self.answer(body.dry_run, || {
            prepare_text(&self.root, Scope::Documents, &ops, body.expect_revision.as_deref(), false)
        })
    }

    fn ack(&self, body: AckBody) -> HttpResponse {
        if body.targets.is_empty() || body.targets.len() > MAX_BATCH {
            return failure(
                400,
                "E-HTTP-BODY",
                format!("expected between 1 and {MAX_BATCH} targets"),
            );
        }
        let request = AckRequest {
            targets: body
                .targets
                .iter()
                .map(|target| format!("{}={}", target.id, target.at))
                .collect(),
            at: None,
            as_text: body.as_text,
            limit: None,
            migrate: false,
            dry_run: body.dry_run,
        };
        self.answer(body.dry_run, || {
            ack::prepare(&self.root, &request, body.expect_revision.as_deref()).map_err(|mut outcome| {
                if is_conflict(&outcome) {
                    outcome.revision = current_revision(&self.root);
                }
                outcome
            })
        })
    }
}
