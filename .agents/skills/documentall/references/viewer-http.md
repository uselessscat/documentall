# Local viewer HTTP API

Applies to `dall` 0.1.0. `dall view --help` shows flags but not HTTP routes; this file records the API used by the embedded viewer. If `dall --version` differs, verify against the binary.

Run from the project root (the directory containing `documentall.toml`, or pass `--root DIR`): `dall view [--edit] [--port N] [--no-open]` serves the embedded viewer on `127.0.0.1` (ephemeral port unless set). It is read-only unless `--edit` is passed. The server rejects foreign `Host` headers and serves only the viewer, the export, and declared assets. With `--edit`, the printed URL includes a write token for that run; treat the URL/token as a password while the server is running.

Routes:

| Route | Purpose |
|---|---|
| `GET /api/session` | Whether editing is enabled. |
| `GET /api/export` | The `documentall.export` JSONL export. |
| `GET /asset/<path>` | A declared asset under the project root. |
| `POST /api/ops` | `{ops, dry_run, expect_revision?}`; same operations and result as `apply`, but here every operation on an existing node must carry `expect_hash` (400 without it). |
| `POST /api/ack` | `{targets: [{id, at}], dry_run?, expect_revision?}`; same rules as `ack`. |
| `POST /api/changes/<id>/confirm` | `{}`; writes the previewed change whose `proposal_id` is `<id>`. |

Write requests require the edit token header (`X-Dall-Token`) and JSON content type; requests are size- and operation-count-limited. Responses use the JSON envelope; hash and revision conflicts are 409, a project that another `dall` is writing is 503, and domain rejections 422. The viewer never edits `.dall` text directly, never commits, and never acknowledges on its own. `POST /api/ack` takes in `as_text` the mentions without a node to accept as text.
