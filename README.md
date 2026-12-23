# documentall

Structured, queryable and verifiable documentation for humans and agents: requirements, decisions, processes, UML/model diagrams and external sources live in `.dall` files with explicit identity (`_nid`), explicit local semantic hash (`_hash`), validated typed references, a canonical format and a declarative profile stored in `.dall` files. It is a local Rust binary, with no server, no database and no network in the core.

## Quickstart

```bash
cargo run -- --root examples/demo check
cargo run -- --root examples/demo check --json
cargo run -- --root examples/demo get FR-14 --json
cargo run -- --root examples/demo fmt --check
cargo run -- --root examples/demo context FR-14 --max-bytes 200 --json
```

`--root DIR` sets the project root (defaults to the current directory) and `--json` may appear before or after the subcommand. Exit codes: `0` success, `1` domain rejection, `2` usage/IO error (including `E-USAGE`, `E-IO` and missing profile `E-PROFILE-MISSING`). `--as-of DATE` accepts only real dates `YYYY-MM-DD`; if omitted, the current UTC date is used.

## v0 syntax (summary)

A file is a root aggregate `kind ID { ... }`; there are no comments in documents. Each field goes on one line `key: value`; children use the same shape and preserve order. Keys are `[a-z][a-z0-9_]*`, except the two reserved keys `_nid` and `_hash`; any other key starting with `_` is rejected with `E-RESERVED-NAME`. Values can be:

- quoted string with only two escapes: `\"` and `\\` (single line);
- bare scalar for enums, numbers and dates (`approved`, `24`, `2026-12-18`);
- reference `@ID` or `@ID as role`;
- multiline prose between a backtick fence (`>= 3`) that opens on the field's line, contains literal text and closes at column 0 with the same length.

Every document node carries explicit `_nid` and `_hash` fields (profile definition nodes under `documentall/` do not):

```text
fr FR-14 {
  _nid: n_e02757a39143278d07db4c5cbb3862e7
  _hash: h1_8f4d2b3231c1ab84f13c6531ff967bb4
  title: "Record informed consent"
  status: approved
  statement: ```
The system must record informed consent before enabling clinical care.
```
  derives_from: @BP.AD.PR-3
  relates: @ADR.PRIV-2 as constrained_by

  ac AC-FR-14-1 {
    _nid: n_24fc529e52562e9e37e7eda1f87ef19c
    _hash: h1_ff553c9401726a751a4919c6d2f8e24c
    statement: "Given a patient without current consent, when they start a care encounter, then the system rejects the start with E-CONSENT-01."
  }
}
```

IDs are `[A-Za-z0-9_.-]+`. Collections are expressed by repeating the field line in file order. Any syntax error stops loading with an exact location and no partial model.

## Identity and hashes (128 bits, explicit, not configurable)

- `_nid` is `n_` + 32 lowercase hex digits (128 bits from the OS CSPRNG through `getrandom`). It is generated when a node is created by `apply create`, is immutable (operations reject attempts with `E-NID-IMMUTABLE`), must be valid (`E-NID-INVALID`), unique project-wide (`E-NID-DUPLICATE`) and present on every document node (`E-NID-MISSING`). It is never derived from the visible ID. `rename` preserves `_nid`.
- `_hash` is `h1_` + 32 lowercase hex digits: the first 128 bits of `SHA-256(preimage)` where the versioned preimage is:
  `b"documentall:hash:v2\0" || b"kind:" || kind || b"\0" || b"id:" || ID || b"\0" || b"fields:" || decimal(field_count) || b"\0"`, followed by each distinct non-reserved field key with at least one non-reference value in lexicographic byte order: `b"f:" || key || b"\0" || decimal(value_count) || b"\0"`, then each value in file order: tag `s` (string, exact bytes), `b` (bare, exact bytes) or `p` (prose after LF normalization and whitespace-collapse normalization, as `normalize_prose`), encoded as `tag || decimal(byte_len) || b":" || value_bytes || b"\0"`.
  Reserved fields (`_nid`, `_hash`), all `Value::Ref` fields, values repeated as references and child nodes are excluded on purpose; reference drift belongs to the future lockfile. A missing `_hash` is `E-HASH-MISSING`, a malformed one `E-HASH-INVALID` and a mismatch with the recalculated value `E-HASH-MISMATCH`.
- Writers (`apply create`/edits and `fmt --write`) materialize `_hash` (and `_nid` for new nodes); read-only commands (`check`, `get`, `refs`, `impact`, `context`, `sources`, `fmt --check`) never write.
- `get --json` exposes `nid` (the explicit `_nid`), `hash` and `local_hash` (both the local semantic hash `h1_...`; `hash` is the materialized `_hash` on a valid node and `local_hash` is the recalculated value) and never lists `_nid`/`_hash` in `fields`.

## Project profile

The profile is a reserved `documentall/` directory of `.dall` files parsed with the real v0 parser; `documentall/` is excluded from the document corpus:

```text
documentall/
  project.dall              # project documentall { name: "..." schema: 1 use_std: true }
  types/<type>.dall         # root `type <type> { label/allow_children/field ... }`
  coverage/<rule>.dall      # root `coverage <rule> { kind/... }`
```

`project.dall` has fixed root kind `project` and ID `documentall`, with fields `name` (quoted string), `schema` (bare number `1`, mandatory) and optional `use_std` (bare boolean, default `false`). `types/<type>.dall` uses the type meta-schema and its root ID must match the file stem; `coverage/<rule>.dall` uses the coverage meta-schema and its root ID must match the file stem. Profile files must not declare `_nid`/`_hash` as fields (`E-PROFILE-RESERVED`). Legacy `documentall.toml` is not supported and is rejected with `E-PROFILE-INVALID`; a missing `documentall/project.dall` is `E-PROFILE-MISSING`.

`use_std: true` merges the embedded standard profile (one `.dall` file per type/rule under `src/domain/stdlib/`); user-defined types with the same name override standard types. `schema --json` keeps the same semantic shape (`project`, `use_std`, `types`, `coverage`) and adds `schema_version: 1`, `name` and `reserved_fields: ["_nid", "_hash"]`. The profile files are part of `revision`: the deterministic manifest hashes documents and profile files (`path\0bytes\0`) sorted by path.

## Canonical format

`documentall fmt [--check|--write] [paths...]` checks or writes the canonical serialization (UTF-8 without BOM, LF, exactly one final newline, two-space indentation, no generated trailing spaces):

- header `kind ID {`, closing `}` at node indentation, one field per line `key: value`;
- `_nid` and `_hash` first (in that order), then all other keys sorted lexicographically; repeated values of one key stay grouped in file/current semantic order; children keep their semantic order;
- one blank line between the header/fields block and the first child, and between sibling children; no double blank lines and no blank line before `}`; an empty node is `kind ID {\n}\n` and a fields-only node has no blank line;
- strings only use `\"` and `\\` escapes; bare scalars and references keep their canonical text;
- prose uses a fence of length `max(3, 1 + longest leading backtick run on any content line)`, opening on the field line `key: ````, LF-normalized literal content (non-empty content ends in newline), closing fence at column 0 followed by newline; empty prose is `key: ```\n````.

`fmt --check` never writes and exits 1 with `E-FMT-NONCANONICAL` per non-canonical file (documents and profile files are included; profile files are serialized without reserved fields). `fmt --write` validates parse/model/hashes first, writes only non-canonical files atomically (temp files + `sync_all` + rename, preserving permissions) and returns the changed files and unified diff. `--check` and `--write` are mutually exclusive and one is required.

## Tier 0 commands

| Command | What it does |
|---|---|
| `check [paths...] [--as-of YYYY-MM-DD]` | Validates profile, syntax, schema, explicit identity/hashes, references, roles, external sources and coverage. With paths, validates and summarizes only the indicated scope (no `..`, absolute paths or symlink escapes; a nonexistent path is `E-USAGE`). |
| `get <ID> [--as-of DATE]` | Node (`nid`, `hash`, `local_hash`), fields (reserved fields hidden), children, parent, file/span and status of referenced sources (`sources`). |
| `refs <ID> [--as-of DATE]` | Outgoing/incoming references (`inverses`), `@ID` mentions filtered to the queried node and linked sources. |
| `impact <ID> [--as-of DATE]` | Dependents via incoming references and text mentions, with distance, `via_field`, `via_role` and `mention`. |
| `context <ID> [--max-bytes N] [--as-of DATE]` | Minimal deterministic context; if it does not fit, marks `incomplete` and `omitted`. Source/coverage errors are shown as a diagnostic or status without preventing reading the node. |
| `trace --gaps [--as-of DATE]` | Coverage gaps required by the profile; the envelope includes all validation diagnostics and fails with any graph error. |
| `sources [--as-of DATE]` | External sources and derived status (`current`, `expired`, `no_snapshot`, `digest_changed`, `pending`); error states produce `ok=false` and exit 1, warnings produce `ok=true`. |
| `schema --json` | Profile types, fields, roles, targets, coverage rules, `schema_version`, `name` and `reserved_fields`. |
| `fmt --check\|--write [paths...]` | Canonical-format gate (`--check`, exit 1 on `E-FMT-NONCANONICAL`) or atomic canonical rewrite (`--write`). |
| `apply --dry-run\|--write [--ops FILE\|-] [--expect-revision HASH] [--as-of DATE]` | Semantic operations by ID on the model: `set`, `add`, `remove`, `create`, `move`, `rename`; validates the whole candidate in memory, serializes touched files canonically, returns `diff` and `impact`, and writes atomically when `--write` is used. |

In `--json`, the envelope of all commands includes `ok`, `version`, `revision` (`sha256:` of the ordered manifest of documents + profile files, or `null` if the project failed to load), `data` and `diagnostics`. `get`, `refs`, `impact` and `context` block only structural graph errors; `E-SOURCE-*` and coverage errors do not prevent reading the node. `check`, `trace`, `sources`, `fmt` and `apply` reject any validation error. `--json` with `--help` or `--version` also emits a JSON envelope.

## JSON example

```json
{
  "ok": true,
  "version": "0.1",
  "revision": "sha256:...",
  "data": {
    "node": {
      "id": "FR-14",
      "kind": "fr",
      "nid": "n_e02757a39143278d07db4c5cbb3862e7",
      "hash": "h1_8f4d2b3231c1ab84f13c6531ff967bb4",
      "local_hash": "h1_8f4d2b3231c1ab84f13c6531ff967bb4",
      "file": "requirements/FR-14.dall",
      "span": { "start": 0, "end": 738 },
      "parent": null,
      "children": ["AC-FR-14-1", "AC-FR-14-2"],
      "fields": [
        {
          "key": "priority",
          "value": "must",
          "value_kind": "bare",
          "span": { "start": 78, "end": 92 },
          "value_span": { "start": 88, "end": 92 }
        }
      ]
    }
  },
  "diagnostics": []
}
```

With `--json`, stdout contains only this envelope (operational logs go to stderr); diagnostics have `code`, `severity`, `file`, `span`, `line`, `column`, `node`, `field` and `message`.

## Semantic apply operations

`apply` accepts strict JSON (`deny_unknown_fields`) with `ops` and optional `expect_revision` (also accepted via `--expect-revision`; mismatch returns `E-REVISION-CONFLICT` without writing). Operations never receive spans, raw `.dall` text or `value_kind`; typed values are:

- `{"kind":"string","text":"..."}` or `{"kind":"string","value":"..."}` (single line);
- `{"kind":"bare","value":"approved"}`;
- `{"kind":"prose","text":"..."}` (normalized to LF, non-empty ends with newline);
- `{"kind":"ref","id":"ADR.PRIV-2","role":"constrained_by"}` (`role` optional).

```json
{
  "expect_revision": "sha256:...",
  "ops": [
    {"op":"set","id":"FR-14","field":"priority","value":{"kind":"bare","value":"should"}},
    {"op":"add","id":"FR-14","field":"relates","value":{"kind":"ref","id":"ADR.PRIV-2","role":"constrained_by"}},
    {"op":"remove","id":"FR-14","field":"relates","value":{"kind":"ref","id":"ADR.PRIV-2","role":"constrained_by"}},
    {"op":"create","parent":"FR-14","type":"ac","id":"AC-FR-14-3","after":"AC-FR-14-2","fields":{"statement":{"kind":"string","value":"Additional criterion."}}},
    {"op":"move","id":"AC-FR-14-3","parent":"FR-14","after":"AC-FR-14-1"},
    {"op":"rename","id":"FR-14","new_id":"FR-15"}
  ]
}
```

Semantics:

- `set`: set/update a non-`many` field (creates the field if absent; for `many` fields use `add`/`remove`). Any typed value is accepted and validated against the schema.
- `add`: append a value to a `many` field, or add the first value to a non-`many` field if absent (a second value is rejected).
- `remove`: with `value`, remove exactly one matching value (0 or >1 matches are rejected); without `value`, remove the whole field.
- `create`: create a child under `parent` with `type`, globally unique `id`, initial `fields` and optional sibling `after`; generates a fresh CSPRNG `_nid` and materializes `_hash`.
- `move`: move an existing child to `parent` at `position: "start"`, `position: "end"` (default end) or `after: "ID"`; preserves the subtree identity and updates the node's file/containment; rejecting moves into self/descendants.
- `rename`: change the visible ID while preserving `_nid`; updates every typed `@old` reference in the project, rejects collisions, and recalculates `_hash` because the ID is part of the preimage. Text mentions are not rewritten.
- Any attempt to modify `_nid`/`_hash` through `set`/`add`/`remove`/`create` fields is rejected (`E-NID-IMMUTABLE` for `_nid`, `E-RESERVED-FIELD` for `_hash` and other `_*` names).

`apply` loads the project, checks `expect_revision`, applies all ops in memory, recalculates `_hash` on touched/created nodes, validates the complete candidate, serializes every touched file canonically, computes diff and impact, and writes only with `--write` via temp files with `sync_all` + rename and rollback on failure. `--dry-run` never writes; an invalid candidate writes nothing. `--ops FILE` must resolve inside the project root (no `..`, symlink escapes or external paths), otherwise exit 2.

## MVP status

Tier 0 implemented in this cut: strict v0 parser with spans, semantic model, explicit 128-bit identity and local hashes, canonical serializer and `fmt`, declarative `.dall` profile with stdlib and coverage, validation of links/roles/types/sources, deterministic queries, semantic editing by ID with dry-run/diff/atomic canonical write and text/JSON CLI. No network, no SQLite and no diagram renderer: diagrams are queryable model nodes and relationships. Scope, acceptance and next-tier details are in [docs/plan-practico.md](docs/plan-practico.md); module architecture and dependency rules are in [docs/arquitectura.md](docs/arquitectura.md).
