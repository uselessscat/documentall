# Validated examples

Checked against `dall` 0.1.0. Every case is self-contained and was run with the installed binary. If `dall --version` differs, use the examples as a starting point and validate with `dall apply --dry-run ... --json` and `dall check --json`; trust the binary's diagnostics.

Run the commands from the project root (the directory containing `documentall.toml`, as resolved in `../SKILL.md`), or add `--root DIR` to each command if you cannot change directory.

## Contents

- [Profile: custom type, local type, and coverage](#profile-custom-type-local-type-and-coverage)
- [Document: requirement with child and acknowledgement](#document-requirement-with-child-and-acknowledgement)
- [Apply: create linked nodes and a child](#apply-create-linked-nodes-and-a-child)
- [External source with verified snapshot](#external-source-with-verified-snapshot)

## Profile: custom type, local type, and coverage

File `types/profile.dall` in a project whose only other file is `documentall.toml`. Includes are present for every built-in type mentioned. Validated with `schema --json` (the types/rule appear) and `check --json` (no diagnostics).

```text
use _std::docs::ac
use _std::docs::fr

_type app::req + _std::docs::fr {
  label: "App requirement"
  child: _std::docs::ac

  _field level {
    kind: enum
    values: low
    values: high
  }

  _type note {
    _field body {
      kind: prose
      required: true
    }
  }
}

_coverage app::coverage::approved_req_needs_ac {
  kind: requires_child
  source_type: _std::docs::fr
  when_field: status
  when_value: approved
  child_type: _std::docs::ac
  severity: error
  message: "An approved requirement must have at least one child acceptance criterion"
}
```

## Document: requirement with child and acknowledgement

File `docs/REQ-1.dall` in a project with `documentall.toml` and this file. Validated with `dall check --strict --json` (exit 0) and `fmt --check --json`. Copy it exactly; if you change content, edit through `dall apply` so `_hash` and `_ack` are maintained.

````text
use _std::docs::ac
use _std::docs::fr

_std::docs::fr REQ-1 {
  _nid: n_e51fa7efbcc6e99a7e3cae6cf3e5df63
  _hash: h1_a0ef955717e6c824dc8f764656b88517
  _ack: h2_14b2b555d06e333805719d3720103214
  priority: must
  statement: ```
The system exports a report as CSV.
```
  status: approved
  title: "Export a report as CSV"

  _std::docs::ac AC-1 {
    _nid: n_098a96e0c0463cbf2306e64449ffe75e
    _hash: h1_d90ecea99898c0fdd7bb4f0543a91210
    statement: "Given no rows, when the export runs, then the file contains only the header."
  }
}
````

## Apply: create linked nodes and a child

Ops file `ops.json` in a project with `documentall.toml`. Validated with `apply --dry-run`, `apply --write`, and `check --json`; the written project has pending acknowledgement warnings for `DEC-1` (incoming reference) and `REQ-1` (has a child), which are findings unless the task includes acknowledging them.

```json
{
  "ops": [
    {"op": "create", "file": "docs/DEC-1.dall", "type": "_std::docs::adr", "id": "DEC-1",
     "fields": {
       "title": {"kind": "string", "value": "Use CSV for report exports"},
       "status": {"kind": "bare", "value": "accepted"},
       "decision": {"kind": "prose", "text": "Reports are exported as CSV."}
     }},
    {"op": "create", "file": "docs/REQ-1.dall", "type": "_std::docs::fr", "id": "REQ-1",
     "fields": {
       "title": {"kind": "string", "value": "Export a report as CSV"},
       "status": {"kind": "bare", "value": "approved"},
       "statement": {"kind": "prose", "text": "The system exports a report as CSV."},
       "priority": {"kind": "bare", "value": "must"},
       "relates": {"kind": "ref", "id": "DEC-1", "role": "constrained_by"}
     }},
    {"op": "create", "parent": "REQ-1", "type": "_std::docs::ac", "id": "AC-1",
     "fields": {"statement": {"kind": "string", "value": "Given no rows, when the export runs, then the file contains only the header."}}}
  ]
}
```

Commands:

```bash
dall apply --dry-run --ops ops.json --json
dall apply --write --ops ops.json --json
dall check --json
```

If acknowledgement is part of the task, re-read each node after `--write` and acknowledge its current hash:

```bash
dall context DEC-1 --json
dall ack DEC-1 --at <current_subtree_hash> --json
dall context REQ-1 --json
dall ack REQ-1 --at <current_subtree_hash> --json
dall check --strict --json
```

## External source with verified snapshot

Create the snapshot file `assets/spec.txt` containing exactly:

```text
Example specification.
```

The SHA-256 of those bytes is `feee2f7f59fcdf1b031c68ccc105d586064f98e48e9a217248de2e9830424e30`.

Ops file `source.json`:

```json
{
  "ops": [
    {"op": "create", "file": "docs/SRC-1.dall", "type": "_std::docs::source", "id": "SRC-1",
     "fields": {
       "url": {"kind": "string", "value": "https://example.com/spec"},
       "title": {"kind": "string", "value": "Example specification"},
       "version": {"kind": "string", "value": "1.0"},
       "checked_at": {"kind": "bare", "value": "2026-12-24"},
       "valid_until": {"kind": "bare", "value": "2027-12-24"},
       "snapshot": {"kind": "string", "value": "assets/spec.txt"},
       "digest": {"kind": "string", "value": "sha256:feee2f7f59fcdf1b031c68ccc105d586064f98e48e9a217248de2e9830424e30"}
     }}
  ]
}
```

```bash
dall apply --write --ops source.json --json
dall sources --as-of 2026-12-24 --json
dall check --as-of 2026-12-24 --strict --json
```

With `--as-of 2026-12-24` the source reports status `current`; the `--as-of` date controls expiry checks.
