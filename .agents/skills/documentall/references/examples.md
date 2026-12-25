# Examples

Each one is complete and independent, and starts from a project that only has `documentall.toml`.

## Contents

- [Profile: custom type, local type, and check](#profile-custom-type-local-type-and-check)
- [Document: requirement with child and acknowledgement](#document-requirement-with-child-and-acknowledgement)
- [Apply: create linked nodes and a child](#apply-create-linked-nodes-and-a-child)
- [Document that depends on an external file](#document-that-depends-on-an-external-file)

## Profile: custom type, local type, and check

`types/profile.dall`. The type takes the fields of `fr`, adds its own, and asks for one of them once the document is approved.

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

  _check approved_has_level {
    strategy: field
    field: level
    when_field: status
    when_value: approved
    severity: warning
    message: "An approved requirement says its level"
  }
}
```

## Document: requirement with child and acknowledgement

`docs/REQ-1.dall`, to recognize the format when reading. It passes `dall check --strict`. Do not use it as a template to write files: create documents with the batch of the next example.

````text
use _std::docs::ac
use _std::docs::fr

_std::docs::fr REQ-1 {
  _nid: n_e51fa7efbcc6e99a7e3cae6cf3e5df63
  _hash: h1_a0ef955717e6c824dc8f764656b88517
  _ack: h2_abf5e91b7d6dddfea42a73129241e710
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

A batch with a decision, a requirement that refers to it, and an acceptance criterion inside the requirement. `REQ-1` is `approved`, and its type requires a criterion from then on, so both have to be in the same batch.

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

After writing it, `dall check` reports `W-ACK-MISSING` for `DEC-1`, because `REQ-1` refers to it, and for `REQ-1`, because it has a child.

## Document that depends on an external file

Keep a copy of the source in the repository and point `_test` to it: when the copy changes, the `_ack` of the document becomes stale and somebody has to read it again. The address goes in an `external` field.

In `documentall.toml`:

```toml
[tests.copy]
kind = "file"
```

Type and document:

```text
_type rule {
  _field url {
    kind: external
  }

  _check copy {
    strategy: copy
  }
}

rule RULE-1 {
  _test: "assets/spec.txt"
  url: "https://example.com/spec"
}
```

The type and the document go in different files. The document is shown without the `_nid` and `_hash` that `dall apply` adds when it creates it. If the copy does not exist, `check` reports `W-TEST-NOT-FOUND`.
