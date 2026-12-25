# `.dall` language reference

Applies to `dall` 0.1.0. `schema --json` shows the effective profile but does not enumerate the profile grammar; this file records the document and profile syntax. If `dall --version` differs, trust the binary's diagnostics and report drift.

Complete file/ops examples live in `examples.md`. Use `dall check --json` to validate what you write.

## Contents

- [File structure](#file-structure)
- [Lexical rules](#lexical-rules)
- [Imports and names](#imports-and-names)
- [Document nodes](#document-nodes)
- [Profile definitions](#profile-definitions)
- [Checks](#checks)
- [Identity, hashes, and acknowledgements](#identity-hashes-and-acknowledgements)
- [Review flag](#review-flag)
- [Canonical format](#canonical-format)
- [Validation](#validation)

## File structure

```text
file      := (use)* (aggregate)+
use       := "use" canonical-name ("as" alias)?
aggregate := kind ID "{" body "}"
body      := (field | aggregate)*
field     := key ":" value
value     := string | bare | reference | raw-prose
```

- UTF-8 without BOM; LF or CRLF input is accepted and the model normalizes to LF.
- No comments exist anywhere; `#` is literal only inside strings or raw prose.
- Zero or more file-local `use` imports precede the first root. A file may contain several top-level roots. A file may declare several profile definitions or several document roots, but never mix profile definitions (`_type`) with document nodes.
- Parsing is strict: the first syntax error stops loading with a location and no partial model. Limits such as nesting depth and file size are enforced by the tool and reported in diagnostics.
- Indentation is not semantic; braces delimit blocks. Inline bodies are accepted, but the canonical form is one item per line.

## Lexical rules

- User field keys match `[a-z][a-z0-9_]*` and cannot start with `_`.
- Instance IDs match `[A-Za-z0-9_.-]+`, are global across the project, cannot start with `_` or end with `.`, and cannot contain `::`. IDs are case-sensitive.
- Reference roles follow the same ID rules.
- Names beginning with `_` belong to the engine. Only reserved profile kinds/fields, the reserved namespace, and reserved document fields accepted by the installed version are legal; any other `_`-prefixed name is rejected. Profile nodes carry no reserved document fields.

### Values

| Form | Syntax | Notes |
|---|---|---|
| String | `"single line"` | Escapes are only `\"` and `\\`; no line breaks. |
| Bare scalar | `approved`, `24`, `2026-12-18`, `true`, `app::req` | `[A-Za-z0-9_.+-]+` segments joined by `::`. The parser leaves it opaque; the profile validates type, enum membership, and allowed spelling. |
| Reference | `@ID` or `@ID as role` | `as` is part of the value; IDs and roles are global and unqualified. |
| Raw prose | `key: ``` ` followed by lines and a closing fence | Opens on the field line with 3+ backticks, content is literal, closing fence at column 0 with length at least the opening fence. Canonical fence length adapts to leading backtick runs in content. CRLF normalizes to LF; non-empty content ends with a newline. |

- Collections repeat the field line in file order. There are no bracket lists, commas, or trailing commas.
- Asset fields take a quoted relative path that must exist under the project root.
- External fields take a value with a scheme (for example `"https://..."`).

## Imports and names

- Type names are canonical: `Type` or `ns::...::Type`; `::` is a dedicated token with no spaces. Namespaces apply only to types; instance IDs and references stay global and unqualified.
- `use _std::docs::fr` binds the short name `fr` for that file.
- `use _std::docs::fr as req` binds the alias `req`.
- `use <namespace>` binds every direct member of that namespace by its short name.
- `use <user::type>` is accepted; user types may also be written by canonical name without an import.
- Imports are file-local and never change the canonical kind stored in the model, hashes, or `schema --json` output.
- Every mention of a built-in `_std::...` type in a project file (root kind, child kind, field `target:`, types named by a check) requires a covering `use` in that file. `apply create` generates needed imports automatically when creating nodes.
- Duplicate short names, alias conflicts, and unknown import paths are validation errors.

## Document nodes

- Every document node requires `_nid` and `_hash`; the engine never derives `_nid` from the ID. Create nodes through `apply create`.
- A node header is `kind ID { ... }` using the canonical kind, or its alias when an import of the file gives that name to another type. Children are nested aggregates in semantic order; the parent type must allow the child's canonical kind.
- Required fields must be present; repeating a field that is not repeatable is an error; unknown keys are errors.
- Field validation covers the effective field kind: string, prose, scalar, enum, date, number, bool, asset, external, and ref. Consult `schema --json` for required fields, enum values, targets, and roles, and follow diagnostics.
- Reference fields validate that the target exists and that its canonical type and role are allowed. Fields marked acyclic reject cycles.
- Free `@ID` mentions inside prose or strings are tracked for impact/reference queries but are not typed edges; a mention without a node produces `W-MENTION-UNRESOLVED` until an acknowledgement accepts it as text (`ack --as-text`). An `@` inside `` `code` ``, a fenced block, a field with `format: code`, or an address (`me@example.com`) is not a mention: write handles and packages as `` `@someone` ``.

## Profile definitions

Profile definitions are roots of kind `_type` in any `.dall` file. They use the same syntax, cannot carry reserved document fields, and reject `@` references. A file cannot mix profile definitions with document nodes.

### Type declarations

- Header: `_type <canonical-name> [ + <component>... ] { ... }`. Components are canonical type names written without `@`.
- Composition creates a new complete type: fields are the union of components plus own fields, allowed children are unioned and deduplicated (a declared `child`, or a local type, replaces the inherited one that it is composed from; declare both to accept both), and checks are inherited. Field-name collisions and composition cycles are errors; components serialize in lexicographic canonical order. An inherited field or check cannot be redeclared.
- A document of a composed type is accepted wherever one of its components is named, at any depth: `target`, `child`, and the `child` and `from` of a check. The reverse is not true, and a type that only has the same fields is not accepted. To extend a standard type, compose from it: the rest of `_std` accepts the result.
- Meta fields directly in `_type`: `label` (string) and repeatable `child: <type>` (bare canonical type name, shallow and non-transitive). A type with no `child:` and no local types accepts no children.
- A `_type X` nested inside `_type Y` defines local type `Y::X`. It is automatically an allowed child of `Y`, is written in documents with its full canonical name, and cannot be used outside `Y`.
- Types are global and declared once; duplicate declarations and unknown node types are errors. The reserved standard namespace cannot be declared by a project.
- Fields are declared with child blocks `_field <name> { ... }`. Attributes:
  - `kind`: required; one of `string`, `prose`, `scalar`, `enum`, `date`, `number`, `bool`, `asset`, `ref`, `external`.
  - `format`: optional; prose only; how outputs present the text: `markdown` (default), `text` (literal) or `code` (one block of code). It never changes the document syntax or hashes. For prose that mixes text and code, keep `markdown` and use inner fences.
  - `required`: optional bare boolean (`true`/`false`), default false.
  - `many`: optional bare boolean, default false; allows repeated field lines.
  - `values`: repeatable; enum only; at least one required, each one a bare scalar (`in_progress`, not `in progress`).
  - `target`: repeatable; ref only; canonical type name or `*` for any type.
  - `role`: repeatable; ref only; with the rules of an ID; declared roles become mandatory for references to that field.
  - `acyclic`: optional bare boolean; ref only; forbids reference cycles.

### Configuration

`documentall.toml` has a mandatory `name` and, optionally, `ack_limit`, `start` (the ID of the document where reading begins; it must exist, and `rename` updates it) and:

```toml
[tests.unit]
kind = "code"
root = ".."                # relative to the project; default "."
paths = ["src", "tests"]   # files or folders under root, without ".."
unlinked = "error"         # tests without a document; default "warning"

[tests.lint]
kind = "command"
command = ["./lint.sh", "{target}"]
timeout = 60               # seconds; default 60, at most 86400
```

| `kind` | Keys | Target of `_test` | Checked |
|---|---|---|---|
| `code` | `paths`, `unlinked` | `path::name` | The test exists. Its code is part of `h2_`. |
| `file` | — | `path` | The file exists. Its bytes are part of `h2_`. |
| `url` | — | `https://...` | Only its form, with a host; there is no network, so its check stays `unchecked`. |
| `command` | `command`, `timeout` | any text | The program exits with 0. Only with `dall check --run`, for the paths given, and `unchecked` otherwise; without a shell, in `root`. `{target}` is replaced in the arguments; without it, the target is the last one. |
| `junit` | `paths` (`*.xml`) | `classname::name`, or `*` | The last run passed. With `*`, all that the reports count: a skipped test, or one counted without detail, leaves it without result. |
| `lcov` | `paths` (`*.info`), `min` (0-100) | file, folder or `*` | Executed lines reach `min`. |

All of them accept `root`. A type opts in with a `_check` whose `strategy` is that name ([Checks](#checks)); the names `field`, `child` and `incoming` are taken by the engine. Its documents write `_test: "<target>"`, or `"<name>:<target>"` when the type has several strategies.

For `code`, `#[test]` functions of `.rs` files and `test`/`it` calls with a literal title in `*.test.*` and `*.spec.*` files of JavaScript and TypeScript are found. Scripts add their groups, `path::outer > inner > title`, and a repeated name gets `#2`. Comments and layout are not changes. With `unlinked = "error"`, a test that no document links makes `dall check` fail without `--strict`; it never blocks reading, `apply` or `ack`. Results of `command`, `junit` and `lcov` never change a hash.

### Checks

`_check <name> { ... }` inside a `_type` asks something of each of its documents. Attributes of every check:

- `strategy`: required; who answers. It decides the other attributes.
- `when_field` / `when_value`: optional; limit it to documents that have the field, or one of the values. `when_value` is repeatable.
- `severity`: `error` (default) or `warning`.
- `message`: why it is asked.

| `strategy` | Attributes | Met when |
|---|---|---|
| `field` | `field` (required) | The field is not empty; a reference must exist. |
| `child` | `child` (required; type or `*`) | It has a child of that type, or of one composed from it. |
| `incoming` | `from` (repeatable types), `field` | Another document refers to it, from those types, or ones composed from them, and in that field. |
| a name of `[tests.<name>]` | `optional` | It has a `_test` of that strategy. With `optional: true` it may have one, and nothing is asked. |

A type needs a check of a strategy for its documents to use it in `_test`. A composed type has the checks of its components; two different ones with the same name are `E-TYPE-COMPOSE-COLLISION`. An unmet check is `E-CHECK-FIELD`, `E-CHECK-CHILD`, `E-CHECK-INCOMING` or `E-CHECK-TEST` (`W-CHECK-*` for warnings): it does not block reading, but an error does block `apply`, so meet it in the same batch or keep the previous stage.

Use `required: true` in a field for what no document can lack at any stage, and a check for what is needed from some stage on. The attributes that the installed version accepts are validated by `dall check --json` and shown by `schema --json`; treat diagnostics as authoritative.

## Identity, hashes, and acknowledgements

- `_nid` is a random per-node identity, globally unique and immutable. It is preserved by `rename` and `move`.
- `_hash` (`h1_`) is the local semantic hash over the node's canonical kind, visible ID, and non-reserved non-reference content. `rename` recalculates it because the visible ID is part of the hash.
- `h2_` is a derived subtree hash computed on demand and never written to `.dall`. It covers the node's local hash, ordered children, outgoing typed references (field key, role, target `_nid` and content), the mentions in its texts (the same, or that there is no node), and the evidence of `_test`.
  - Content changes propagate `h2_` to ancestors.
  - Adding, removing, moving, or reordering children changes affected parents' `h2_`.
  - Pointing a reference to another node, or changing its role, changes the source node's `h2_`.
  - Changing a node, or one of its children, changes the `h2_` of those that refer to it or mention it. It stops there: those that point to them do not change.
  - Creating the node that a mention lacked, or deleting the one it had, changes the `h2_` of the document that mentions it.
  - `rename` changes the renamed node's own `_hash` and therefore its `subtree_hash`; its existing `_ack` becomes stale. Referrers' stored `_ack` values do not change solely because the target ID was rewritten, because reference hashing uses the target's `_nid` and its content without the ID. Documents that mention it do change, because their text does.
  - `_ack` and `_flag` are excluded from both hashes.
- `_ack` stores the last accepted `h2_` value. A document node requires `_ack` when it has children or is the target of at least one typed incoming reference from another node, or is a root with a reference, a mention or a `_test`; the others may omit it. Missing or stale acknowledgements are reported by `check` as warnings and become errors under `--strict` for commands that honour it. `ack` rejects with `E-ACK-UNRESOLVED` the mentions without a node of the document and its children unless `--as-text <NAME>` names each one. It only edits the reserved `_ack` field of existing document nodes.

## Review flag

- `_flag: suspicious` is the accepted review flag value. It is optional; profile nodes reject it.
- It is excluded from hashes, so setting or clearing it does not change hashes or stale an `_ack`; it does change the project revision.
- Write it only through the `apply` `flag` operation or the viewer, never through `set`.

## Canonical format

`dall fmt --check|--write` implements canonical serialization and is authoritative; never hand-format for byte-exact output. `fmt --check` never writes and fails when any document or profile file is non-canonical. `fmt --write` validates first and atomically rewrites only non-canonical files.

## Validation

`dall check --json` runs profile, syntax, schema, identity/hash, reference/role, checks, acknowledgement, and mention validation. Diagnostics report code, severity, file, location, optional node/field, and message. Structural errors block reads and writes; unmet checks are reported while reads succeed. Fix the reported cause and re-run validation.
