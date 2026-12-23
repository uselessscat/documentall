# documentall

Structured, queryable and verifiable documentation for humans and agents: requirements, decisions, processes, UML/model diagrams and external sources live in `.dall` files with explicit identity (`_nid`), explicit local semantic hash (`_hash`), a derived subtree hash (`h2_`) behind the inline anti-rot acknowledgement (`_ack`), validated typed references, a canonical format and a declarative profile written in `.dall` files (canonical type namespaces, composition and file-local imports) configured by a minimal `documentall.toml`. It is a local Rust binary, with no server, no database, no lockfile and no network in the core.

## Quickstart

Global install (`dall` executable; package name `documentall`):

```bash
cargo install --path .
dall --version
```

Local build:

```bash
cargo run -- --root examples/demo check
cargo run -- --root examples/demo check --json
cargo run -- --root examples/demo get FR-14 --json
cargo run -- --root examples/demo fmt --check
cargo run -- --root examples/demo context FR-14 --max-bytes 200 --json
cargo run -- --root examples/demo check --strict --json
cargo run -- --root examples/demo ack FR-14 --at h2_82792dcfdf07108b457e2dd6f9487ee3 --json
```

`--root DIR` sets the project root (defaults to the current directory) and `--json` may appear before or after the subcommand. Exit codes: `0` success, `1` domain rejection, `2` usage/IO error (including `E-USAGE`, `E-IO` and missing profile `E-PROFILE-MISSING`). `--as-of DATE` accepts only real dates `YYYY-MM-DD`; if omitted, the current UTC date is used.

## v2 syntax (summary)

A file is zero or more file-local `use` imports followed by one root aggregate `kind ID { ... }`; there are no comments in documents. Each field goes on one line `key: value`; children use the same shape and preserve order. A body may also be written inline (`_field priority { kind: enum values: must values: should }`); the canonical form is one item per line.

**Reserved names.** In a name position (node kind, namespace segment, type name, field key, instance ID, reference role) a name starting with `_` belongs to the engine. The only accepted reserved kinds are `_type`, `_field` and `_coverage`; the only accepted reserved namespace segment is `_std`; the only accepted reserved document keys are `_nid`, `_hash` and `_ack`. Every other `_`-prefixed name is rejected with `E-RESERVED-NAME`.

**Canonical names.** Node kinds and type references may be bare (`fr`) or qualified with `::` (`bank::fr`, `_std::docs::fr`, `_std::docs::diagrams::class`). Instance IDs and `@` references stay global and unqualified. `:` is exclusive to `key: value`, so bare values use `[A-Za-z0-9_.+-]+` segments joined by `::` (external URLs and digests go inside quoted strings).

Values can be:

- quoted string with only two escapes: `\"` and `\\` (single line);
- bare scalar for enums, numbers, dates and canonical type names (`approved`, `24`, `2026-12-18`, `bank::fr`);
- reference `@ID` or `@ID as role`;
- multiline prose between a backtick fence (`>= 3`) that opens on the field's line, contains literal text and closes at column 0 with the same length.

Every document node carries explicit `_nid` and `_hash` fields (profile definition nodes do not):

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

IDs are `[A-Za-z0-9_.-]+` and cannot start with `_`; reference roles follow the same rule. Collections are expressed by repeating the field line in file order. Any syntax error stops loading with an exact location and no partial model.

Imports come first, before the root node:

```text
use _std::docs::diagrams::class as class
use _std::docs::fr
use _std::docs::diagrams
```

`use <canonical-type> as <alias>` binds a file-local alias, `use <canonical-type>` binds the short (last) segment and `use <namespace>` binds every direct member of that namespace by its short name. Imports are file-local: they never change the canonical name stored in the model, the hash or `schema --json`. Collisions are `E-IMPORT-AMBIGUOUS` (short names) or `E-IMPORT-ALIAS-CONFLICT` (aliases), an unknown path is `E-IMPORT-UNKNOWN`, and mentioning a `_std` type in a project file without a covering import is `E-IMPORT-REQUIRED` (the standard library is imported manually). User types are global and may always be written with their canonical name.

## Identity and hashes (128 bits, explicit, not configurable)

- `_nid` is `n_` + 32 lowercase hex digits (128 bits from the OS CSPRNG through `getrandom`). It is generated when a node is created by `apply create`, is immutable (operations reject attempts with `E-NID-IMMUTABLE`), must be valid (`E-NID-INVALID`), unique project-wide (`E-NID-DUPLICATE`) and present on every document node (`E-NID-MISSING`). It is never derived from the visible ID. `rename` preserves `_nid`.
- `_hash` is `h1_` + 32 lowercase hex digits: the first 128 bits of `SHA-256(preimage)` where the versioned preimage is:
  `b"documentall:hash:v2\0" || b"kind:" || kind || b"\0" || b"id:" || ID || b"\0" || b"fields:" || decimal(field_count) || b"\0"`, followed by each distinct non-reserved field key with at least one non-reference value in lexicographic byte order: `b"f:" || key || b"\0" || decimal(value_count) || b"\0"`, then each value in file order: tag `s` (string, exact bytes), `b` (bare, exact bytes) or `p` (prose after LF normalization and whitespace-collapse normalization, as `normalize_prose`), encoded as `tag || decimal(byte_len) || b":" || value_bytes || b"\0"`.
  Reserved fields (`_nid`, `_hash`, `_ack`), all `Value::Ref` fields, values repeated as references and child nodes are excluded on purpose; children and reference drift are covered by the derived subtree hash `h2_` below. A missing `_hash` is `E-HASH-MISSING`, a malformed one `E-HASH-INVALID` and a mismatch with the recalculated value `E-HASH-MISMATCH`.
- Writers (`apply create`/edits and `fmt --write`) materialize `_hash` (and `_nid` for new nodes); read-only commands (`check`, `get`, `refs`, `impact`, `context`, `sources`, `fmt --check`) never write.
- `get --json` exposes `nid` (the explicit `_nid`), `hash` and `local_hash` (both the local semantic hash `h1_...`; `hash` is the materialized `_hash` on a valid node and `local_hash` is the recalculated value) and never lists `_nid`/`_hash`/`_ack` in `fields`.
- The preimage uses the **canonical** kind (`bank::fr`, `_std::docs::fr`), so a node written with a file-local short name hashes exactly like the same node written canonically. `_ack` is excluded from both hashes.

## Derived subtree hash (`h2_`) and anti-rot acknowledgements (`_ack`)

`_hash` is local: it cannot see children or references, so it cannot detect rot in what a node depends on. The engine derives a second hash that is **never written to `.dall`**: `h2_` + 32 lowercase hex digits (first 128 bits of `SHA-256`), computed on demand over a validated project. Its versioned preimage is:

```text
b"documentall:subtree:v1\0"
b"h1:" || <the node's own h1_ string> || b"\0"
b"children:" || decimal(child_count) || b"\0"
  for each child in document order: b"c:" || child_nid || b"\0" || child_h2 || b"\0"
b"refs:" || decimal(ref_count) || b"\0"
  for each outgoing typed reference, ordered by (field key, occurrence):
      b"r:" || field_key || b"\0" || role_or_empty || b"\0" || target_nid || b"\0"
```

Consequences:

- adding, removing or reordering children changes the parent's `h2_` (children are hashed in document order with their `_nid` and their own `h2_`, so moving a child changes both parents);
- changing a child's content changes its `h2_` and every ancestor's;
- references contribute only `field key + role + target _nid` — never the textual target ID nor any inline hash — so `rename` does **not** invalidate the referrer while re-pointing a reference (different `_nid`) or changing its role does;
- reference entries are ordered by field key and then by occurrence inside that key, so `fmt` never changes a `h2_`;
- `_ack` is excluded from `h1_` and `h2_`: acknowledging never changes a hash;
- a missing `_nid` or an unresolved reference target hashes the placeholder `?` instead of panicking (such a project is invalid and its structural diagnostics are reported independently of `h2_`).

`_ack` is a reserved document field holding the last `h2_` the node was read and accepted at. There is **no lockfile**: everything lives in the node.

- **Obligation.** A document node requires `_ack` when (a) it is the target of at least one typed incoming reference from another node, or (b) it has children. Leaf nodes without incoming references may omit it. Profile nodes (`_type`, `_field`, `_coverage`) never carry `_ack` (`E-ACK-PROFILE`).
- **Format.** `_ack` must be `h2_` + 32 lowercase hex digits; anything else is `E-ACK-INVALID` and a repeated `_ack` is `E-FIELD-DUPLICATE`.
- **States.** `check` reports `W-ACK-MISSING` (required and absent) and `W-REF-STALE` (present but different from the current `h2_`; the message lists the current hash, the stored one, the affected incoming references and the exact `context`/`ack --at` commands). Both are warnings by default (exit 0).
- **`--strict`** (global flag, honoured by `check`, `trace`, `sources`, `fmt` and `apply`) promotes every validation warning to an error: codes stay stable (`W-*`), the reported severity becomes `error` and the command exits 1.
- **`ack`.** `documentall ack <ID> --at <h2_...>` and `documentall ack <ID1>=<h2_...> <ID2>=<h2_...> ...` write `_ack`. `--at` is mandatory for the single-ID form (proof of reading); a value that is not the node's current `h2_` is `E-ACK-HASH-MISMATCH` (exit 1, nothing written). `ack` only updates the reserved `_ack` field of existing document nodes (never `_nid`, `_hash`, relationships or other files), re-serializes the touched files canonically, validates the whole candidate before writing and writes atomically. `--dry-run` previews the diff without writing; acknowledging an already up-to-date node is a no-op with empty `changed_files`.
- **Determinism.** `ack` validates structure and identity with `as_of = None`, so it never depends on the current date (source expiry is still reported by `check`).
- **Limit.** `ack_limit` in `documentall.toml` (default `30`, exposed as `ack_limit_default` in `schema --json`) is the maximum number of nodes one invocation may acknowledge; `--limit N` overrides it for that invocation. Asking for more is `E-ACK-LIMIT` (exit 1, nothing written) and `--limit 0` is a usage error (exit 2).
- **Agent flow.** `context <ID>` (or `get --json`) → read `subtree_hash` → `ack <ID> --at <h2_...>` → `check --strict`. Authorship and review stay in Git/CI; the engine only records that the content and its dependencies were read at a given hash.
- `get --json` exposes `subtree_hash`, `ack`, `ack_status` (`ok|stale|missing`) and `needs_ack`; `refs --json` exposes `subtree_hash`/`local_hash`; `context` prints them in its identity block; `check` reports `pending_acks`. Reserved fields are never listed in `fields`.

## Project profile (v2)

There is **no reserved directory**. The engine scans every `.dall` file under the root (skipping `.git`, `target`, `node_modules`, hidden entries and symlinks) and classifies it by its root kind: `_type`/`_coverage` are profile definitions, anything else is a document. Project configuration lives in a minimal `documentall.toml`:

```toml
name = "documentall-bank"
schema = 2
ack_limit = 30   # optional; max nodes acknowledged per `ack` invocation (default 30)
```

TOML only carries project configuration (`name`, `schema`, `ack_limit`); unknown keys, a missing `name`/`schema` or a `schema` other than `2` are `E-PROFILE-INVALID`, and a missing file is `E-PROFILE-MISSING`. Types, fields and coverage rules are never declared in TOML.

Definitions may live in any path (`types/`, `coverage/`, …):

```text
use _std::docs::fr

_type bank::fr + _std::docs::fr {
  child: _std::docs::ac

  _field risk_class {
    kind: enum
    values: low
    values: high
  }

  _type local_ac {
    _field statement {
      kind: prose
    }
  }
}
```

- `_type <canonical-name> [ + <component>... ] { ... }` declares a type; `+` introduces one or more component types written **without `@`**. A composed type is a new complete type (no subtyping): fields are the union of components plus its own, `child:` is unioned with dedupe, coverage rules are never inherited.
- Field-name collisions between components (or with own fields) are `E-TYPE-COMPOSE-COLLISION` naming both origins; a repeated component is `E-TYPE-COMPOSE-DUPLICATE`; a composition cycle is `E-TYPE-COMPOSE-CYCLE` with the path. An empty body (`_type bank::fr + _std::docs::fr {}`) is an explicit alias. Components are listed in lexicographic canonical order in `schema --json` and in the canonical serialization.
- Meta fields of `_type` are bare `label` and repeatable `child: <type>`; fields are declared only with `_field <name> { kind/required/many/values/target/role/acyclic }` children. `allow_children` no longer exists, and a type that declares no `child:` and no local type accepts no children.
- `child:` is shallow (not transitive) and `child:` cycles between types are allowed.
- A `_type X` nested inside `_type Y` defines a **local type** with canonical name `<Y>::<X>`; it is automatically an allowed child of `Y` and cannot be used outside `Y` (`E-LOCAL-TYPE-OUTSIDE`: not as a document root kind, not in `child:`/`target:`/composition of another type, not in coverage rules). Inside documents it is written with its full canonical name.
- `@` in profile declarations is rejected with `E-PROFILE-REF-NOT-ALLOWED`; `@` is reserved for instance references.
- `_coverage <canonical-name> { kind/source_type/target_type/when_field/when_value/child_type/field/from_type/severity/message }` declares a rule.

The embedded standard library (`src/domain/stdlib/`) always provides `_std::docs::*` types and `_std::coverage::*` rules; `_std` is reserved and cannot be declared by a project. `use_std` is gone: a file must `use` a std type before mentioning it.

`schema --json` exposes `schema_version: 2`, `project`/`name`, `ack_limit`, `ack_limit_default`, `reserved_fields: ["_nid","_hash","_ack"]`, `reserved_kinds`, `reserved_namespaces`, and for every canonical type its `components`, `fields` (each with `origin`), `children`, `local_types` and `owner`, plus the named `coverage` rules. `project_revision` covers `documentall.toml` plus every `.dall` file considered (documents and definitions).

## Canonical format

`documentall fmt [--check|--write] [paths...]` checks or writes the canonical serialization (UTF-8 without BOM, LF, exactly one final newline, two-space indentation, no generated trailing spaces):

- file-local `use` imports first, sorted by path and alias, one per line, followed by exactly one blank line;
- header `kind ID {` (or `kind NAME + comp comp {` for a composed `_type`, components in lexicographic order), closing `}` at node indentation, one field per line `key: value`;
- `_nid`, `_hash` then `_ack` first (in that order), then all other keys sorted lexicographically; repeated values of one key stay grouped in file/current semantic order; children keep their semantic order;
- one blank line between the header/fields block and the first child, and between sibling children; no double blank lines and no blank line before `}`; an empty node is `kind ID {\n}\n` and a fields-only node has no blank line;
- strings only use `\"` and `\\` escapes; bare scalars and references keep their canonical text;
- prose uses a fence of length `max(3, 1 + longest leading backtick run on any content line)`, opening on the field line `key: ````, LF-normalized literal content (non-empty content ends in newline), closing fence at column 0 followed by newline; empty prose is `key: ```\n````.

`fmt --check` never writes and exits 1 with `E-FMT-NONCANONICAL` per non-canonical file (documents and profile files are included; profile files are serialized without reserved fields). `fmt --write` validates parse/model/hashes first, writes only non-canonical files atomically (temp files + `sync_all` + rename, preserving permissions) and returns the changed files and unified diff. `--check` and `--write` are mutually exclusive and one is required.

## Tier 0 commands

| Command | What it does |
|---|---|
| `check [paths...] [--as-of YYYY-MM-DD]` | Validates profile, syntax, schema, explicit identity/hashes, references, roles, external sources and coverage. With paths, validates and summarizes only the indicated scope (no `..`, absolute paths or symlink escapes; a nonexistent path is `E-USAGE`). |
| `get <ID> [--as-of DATE]` | Node (`nid`, `hash`, `local_hash`, `subtree_hash`, `ack`, `ack_status`, `needs_ack`), fields (reserved fields hidden), children, parent, file/span and status of referenced sources (`sources`). |
| `refs <ID> [--as-of DATE]` | Outgoing/incoming references (`inverses`), `@ID` mentions filtered to the queried node, linked sources and the node's `subtree_hash`/`local_hash`. |
| `impact <ID> [--as-of DATE]` | Dependents via incoming references and text mentions, with distance, `via_field`, `via_role` and `mention`. |
| `context <ID> [--max-bytes N] [--as-of DATE]` | Minimal deterministic context; if it does not fit, marks `incomplete` and `omitted`. Source/coverage errors are shown as a diagnostic or status without preventing reading the node. |
| `trace --gaps [--as-of DATE]` | Coverage gaps required by the profile; the envelope includes all validation diagnostics and fails with any graph error. |
| `sources [--as-of DATE]` | External sources and derived status (`current`, `expired`, `no_snapshot`, `digest_changed`, `pending`); error states produce `ok=false` and exit 1, warnings produce `ok=true`. |
| `schema --json` | Canonical profile types (components, field origins, children, local types, owners), coverage rules, `schema_version`, `name`, `ack_limit`, `ack_limit_default`, `reserved_fields`, `reserved_kinds` and `reserved_namespaces`. |
| `fmt --check\|--write [paths...]` | Canonical-format gate (`--check`, exit 1 on `E-FMT-NONCANONICAL`) or atomic canonical rewrite (`--write`). |
| `apply --dry-run\|--write [--ops FILE\|-] [--expect-revision HASH] [--as-of DATE]` | Semantic operations by ID on the model: `set`, `add`, `remove`, `create`, `move`, `rename`; validates the whole candidate in memory, serializes touched files canonically, returns `diff`, `impact` and the pending acknowledgements (`stale_acks`, `ack_needed`), and writes atomically when `--write` is used. With `--strict` it fails without writing while any warning (including pending acknowledgements) remains. |
| `ack <ID> --at <h2_...>` / `ack <ID>=<h2_...> ...` | Writes the reserved `_ack` field with the node's current derived subtree hash (`--limit N`, `--dry-run`); mismatch is `E-ACK-HASH-MISMATCH`, exceeding the effective limit is `E-ACK-LIMIT`. |

In `--json`, the envelope of all commands includes `ok`, `version`, `revision` (`sha256:` of the ordered manifest of documents + profile files, or `null` if the project failed to load), `data` and `diagnostics`. `get`, `refs`, `impact` and `context` block only structural graph errors; `E-SOURCE-*` and coverage errors do not prevent reading the node. `check`, `trace`, `sources`, `fmt`, `apply` and `ack` reject any validation error. `--strict` (global) turns warnings into errors for `check`, `trace`, `sources`, `fmt` and `apply`; read commands and `ack` are unaffected. `--json` with `--help` or `--version` also emits a JSON envelope.

## JSON example

```json
{
  "ok": true,
  "version": "0.1",
  "revision": "sha256:...",
  "data": {
    "node": {
      "id": "FR-14",
      "kind": "_std::docs::fr",
      "nid": "n_e02757a39143278d07db4c5cbb3862e7",
      "hash": "h1_8f4d2b3231c1ab84f13c6531ff967bb4",
      "local_hash": "h1_8f4d2b3231c1ab84f13c6531ff967bb4",
      "subtree_hash": "h2_82792dcfdf07108b457e2dd6f9487ee3",
      "ack": "h2_82792dcfdf07108b457e2dd6f9487ee3",
      "ack_status": "ok",
      "needs_ack": true,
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
    {"op":"create","parent":"FR-14","type":"_std::docs::ac","id":"AC-FR-14-3","after":"AC-FR-14-2","fields":{"statement":{"kind":"string","value":"Additional criterion."}}},
    {"op":"move","id":"AC-FR-14-3","parent":"FR-14","after":"AC-FR-14-1"},
    {"op":"rename","id":"FR-14","new_id":"FR-15"}
  ]
}
```

Semantics:

- `set`: set/update a non-`many` field (creates the field if absent; for `many` fields use `add`/`remove`). Any typed value is accepted and validated against the schema.
- `add`: append a value to a `many` field, or add the first value to a non-`many` field if absent (a second value is rejected).
- `remove`: with `value`, remove exactly one matching value (0 or >1 matches are rejected); without `value`, remove the whole field.
- `create`: create a child under `parent` with the **canonical** `type` name, globally unique `id`, initial `fields` and optional sibling `after`; generates a fresh CSPRNG `_nid` and materializes `_hash`. It never materializes `_ack`: acknowledging is an explicit `ack` act, so a created node that requires one (children or an incoming reference created in the same batch) shows up in `ack_needed`. Reserved profile kinds and IDs starting with `_` are rejected (`E-RESERVED-NAME`), and a local type can only be created inside an instance of its owner (`E-LOCAL-TYPE-OUTSIDE`).
- `move`: move an existing child to `parent` at `position: "start"`, `position: "end"` (default end) or `after: "ID"`; preserves the subtree identity and updates the node's file/containment; rejecting moves into self/descendants.
- `rename`: change the visible ID while preserving `_nid`; updates every typed `@old` reference in the project, rejects collisions, and recalculates `_hash` because the ID is part of the preimage. Text mentions are not rewritten.
- Any attempt to modify `_nid`/`_hash`/`_ack` through `set`/`add`/`remove`/`create` fields is rejected (`E-NID-IMMUTABLE` for `_nid`, `E-RESERVED-FIELD` for the other reserved names).
- `apply` **never** writes `_ack`: edits, moves and renames leave acknowledgements untouched and report the affected nodes in `stale_acks` (stored `_ack` no longer matches) and `ack_needed` (required and absent), each with `id`, `nid`, `file`, `subtree_hash`, `ack` and the affected incoming references. Without `--strict` the write proceeds and warns; with `--strict` the command fails (exit 1) without writing.

`apply` loads the project, checks `expect_revision`, applies all ops in memory, recalculates `_hash` on touched/created nodes, validates the complete candidate, serializes every touched file canonically, computes diff and impact, and writes only with `--write` via temp files with `sync_all` + rename and rollback on failure. `--dry-run` never writes; an invalid candidate writes nothing. `--ops FILE` must resolve inside the project root (no `..`, symlink escapes or external paths), otherwise exit 2.

## MVP status

Tier 0 implemented in this cut: strict v2 parser with spans, semantic model, explicit 128-bit identity and local hashes, canonical serializer and `fmt`, declarative `.dall` profile with canonical namespaces, composition, local types, file-local imports, stdlib and coverage, minimal `documentall.toml` configuration, validation of links/roles/types/sources, deterministic queries, semantic editing by ID with dry-run/diff/atomic canonical write and text/JSON CLI. The anti-rot layer is implemented as well: derived subtree hashes (`h2_`), inline `_ack` with an explicit obligation rule, `W-ACK-MISSING`/`W-REF-STALE` warnings, `--strict` promotion, the `ack` command and the configurable `ack_limit` — with no lockfile and no `@ID$hash` reference syntax yet. No network, no SQLite and no diagram renderer: diagrams are queryable model nodes and relationships. Scope, acceptance and next-tier details are in [docs/plan-practico.md](docs/plan-practico.md); module architecture and dependency rules are in [docs/arquitectura.md](docs/arquitectura.md).
