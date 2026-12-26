---
name: documentall
description: Reads, searches, edits, validates, and acknowledges structured documentation stored in `.dall` or `.dall.yml` files with the `dall` CLI. Use when a repository contains `.dall` or `.dall.yml` files or `documentall.toml`; when asked to find, create, change, rename, or delete requirements, decisions, or other documentall nodes, define their types and checks, or link tests to documents; or when `dall` reports a diagnostic such as `W-TEST-UNLINKED`, `W-REF-STALE`, or `E-HASH-MISMATCH`. Also for Spanish requests such as "documenta esto en documentall", "actualiza el requisito", or "arregla el dall check". Not for generic Markdown documentation or other documentation tools.
---

# documentall (`dall`)

A documentall project is a tree of `.dall` files, or `.dall.yml` in YAML, holding typed nodes: fields, children, and references (`@ID`) to other nodes. The tool stores in each node an identity (`_nid`), a content hash (`_hash`), and, when somebody has reviewed it, an acknowledgement (`_ack`) of the exact state they read.

Install with `cargo install documentall`; the executable is `dall`.

## Core rules

1. **Change documents only through `dall apply`.** It maintains `_nid` and `_hash`, and validates the whole project before writing. Editing a document by hand breaks its hash, and that blocks every edit of the project. Only `documentall.toml` and type definitions (files whose roots are `_type`) are edited by hand.
2. **Acknowledge only when the task asks for it.** `_ack` states that somebody reviewed the node. Diagnostics print a ready-made `dall ack` command; that is not a request to run it. Otherwise, report the pending nodes.
3. **Ask the project, do not guess.** Types, fields, enum values, and roles come from `dall schema list` and `dall schema get`; flags come from `dall <command> --help`. This skill covers what those two do not say. If it disagrees with the installed binary, follow the binary and report the difference.

## Find the project root

The root is the closest folder with a `documentall.toml`, going up from the target file. A repository can have several, often not at its top (for example `docs/`). Run `dall` from the root or pass `--root DIR`. Paths given to `dall` are relative to the root and cannot leave it.

## Read

```bash
dall check                          # state of the project before touching it
dall search export csv              # find nodes by words or ID, typos allowed
dall context REQ-1                  # one node: fields, children, references, tests, hashes
dall refs REQ-1                     # direct references in and out
dall impact REQ-1                   # everything that depends on it, at any distance
dall trace                          # checks that documents do not meet
```

- Read without `--json`, unless you need to parse. The node is in `.data.node`, and `fields` is a list with one item for each value:

  ```bash
  dall get REQ-1 --json | jq -r '.data.node | .subtree_hash, (.fields[] | select(.field == "status") | .value.value)'
  ```

- Only `dall check` lists every diagnostic. The other commands give those of what you asked for, and count the rest by code (`omitted_diagnostics` in JSON). In a project with many pending reviews, use `dall check --summary`: errors in full, warnings as counts.
- Use `search` instead of grep. It does not know synonyms: if nothing appears, add `--match related` or try other words. `--field title` looks only in a field.
- To choose documents, `search`, `export` and the `where` of `apply` have the same filters: `--id 'FR-*'`, `--type <type>`, `--folder`, `--parent <ID>`, and `--without <field>`, for what a type still has to say. To read many in full, `dall export --type <type>` gives one JSON line each; do not export the whole project to filter it yourself.
- `schema` is long. List the types, then read the one you need:

  ```bash
  dall schema list
  dall schema get app::req      # or `req`, if only one type is called like that
  ```

  Prefer the types that the project already uses. The list omits the standard `_std::docs` types that nothing uses, but `dall schema get <type>` shows them too; `references/syntax.md` lists them.

## Edit

1. **Read** every node you will change with `context`. Keep its `hash` (`h1_`) and `subtree_hash` (`h2_`). Before `rename` or `delete`, also run `impact`.
2. **Write the operations** as JSON in a temporary file outside the repository:

   ```json
   {"ops": [
     {"op": "set", "id": "REQ-1", "expect_hash": "h1_...", "field": "status",
      "value": {"kind": "bare", "value": "approved"}}
   ]}
   ```

3. **Preview** and read the diff and the diagnostics:

   ```bash
   dall apply --ops /tmp/ops.json
   ```

   Nothing is written yet. It shows only what your change brings: new diagnostics, and the nodes whose review it leaves pending.

4. **Write** the same file, adding `--write`. New nodes get other `_nid` and hashes than in the preview.
5. **Verify** with `dall check --summary`. Fix every error, and report the warnings that your change added, which are those that `apply` showed.

A batch is all or nothing. Operations run in order, and the project is validated once at the end, so one batch can create nodes that refer to each other, or change a status together with what that status requires. An error in any node of the project, even one you did not touch, rejects the batch, except an unmet check that was already there.

### Operations

| `op` | Keys (`?` = optional) | Effect |
|---|---|---|
| `set` | `id`, `field`, `value` | Sets or replaces a field that is not `many`. |
| `add` | `id`, `field`, `value` | Appends a value to a `many` field or to `_test`, or sets an absent field. |
| `remove` | `id`, `field`, `value?` | Removes the one value that is equal to `value`, or the whole field without it. |
| `replace` | `id`, `field`, `old`, `new`, `all?` | Changes a piece of a text without sending the rest, or the whole value of what is not a text. A reference keeps its role. If one text has `old` several times, give more of it, or `"all": true`. |
| `create` | `type`, `id`, `fields?`, and `parent` + `after?`, or `file` | Creates a child of `parent` (last, or after the sibling `after`), or a root in a new file. |
| `move` | `id`, and `parent` + `after?` or `position?` (`start`, `end`), or `file` | Moves a node, also a root, under `parent` (by default at the end), or to a new document of its own. Never `delete` and `create` instead: that loses its `_nid`. |
| `rename` | `id`, `new_id` | Changes the ID and rewrites all its references and mentions. |
| `retype` | `id`, `type`, `fields?` | Changes the type of a node, which keeps its `_nid`. `fields` says where each field goes: `{"owner": "author", "notes": null}`, where `null` drops it. In the same batch, `set` what the new type asks for. |
| `flag` | `id`, `flag` | Marks the node for review with `"suspicious"`, or clears the mark with `null`. |
| `delete` | `id` | Deletes the node and its descendants, and the file if it was its only root. Remove the references to it in the same batch. |

- `type` is the full name (`_std::docs::fr`, not `fr`). Imports are added for you.
- In place of `id`, every operation except `create` and `rename` takes `where`, for all the documents that answer to it. Never write a script that repeats an operation for each document:

  ```json
  {"op": "set", "where": {"type": "app::req", "without": "owner"}, "field": "owner",
   "value": {"kind": "string", "value": "platform"}}
  ```

  Its keys are the filters of `search` (`id`, `type`, `folder`, `parent`, `without`), each one a text or a list. The preview says how many documents matched and how many change: check that it is what you expected. `expect_hash` does not go with it; use `expect_revision`, next to `ops`, with the `revision` of a previous `--json` answer.
- A value of `fields` in `create` can be a list, for a `many` field.
- `replace` also changes one value of a `many` field in its place, when it is not a text or you give the whole text.
- `file` goes without an extension (`docs/REQ-1`): the project adds `.dall`, or `.dall.yml` with `format = "yaml"`. It must not exist, and its folders are created. `apply` cannot add a second root to an existing file.
- `expect_hash` is accepted by every operation with an `id` except `create`, and rejects the batch if the node on disk is not the one you read. Always send it: without it, you overwrite what others changed in the meantime. `h1_` covers the node's own fields; use `h2_` when you relied on its references, tests, or children.

### Values

Values are written as `get` and `export` give them, so what you read can be pasted. The `kind` of a value depends on the `kind` of the field in `schema`:

| Kind of field | Value |
|---|---|
| `string`, `asset` (path from the root), `external` (URL) | `{"kind": "string", "value": "One line"}` |
| `prose` | `{"kind": "prose", "value": "Several\nlines"}` |
| `enum`, `bool`, `number`, `date` (`YYYY-MM-DD`), `scalar` | `{"kind": "bare", "value": "approved"}` |
| `ref` | `{"kind": "ref", "id": "DEC-1", "role": "constrained_by"}`. `role` is mandatory if the field declares roles, and forbidden if not. |
| `_test` | `{"kind": "string", "value": "src/math.rs::adds"}` |

A new name does not ask for a new review: after `rename`, the acknowledgements that were in force stay so. A `move` does ask for it in the old and the new parent, marked as `stale only because of the move`.

In `string` and `prose`, `@ID` mentions a node and is checked. Write other uses of `@` as code: `` `@someone` ``.

## Change a type

Never delete and create documents again because their type changed: that loses their `_nid`, their references, and their acknowledgements. Use `dall schema apply`, with the same JSON and `--write` as `dall apply`, on an address: a type `app::req`, its field `app::req.owner`, or its check `app::req._check.has_owner`.

```json
{"ops": [
  {"op": "move", "id": "app::duty", "parent": "app::law"},
  {"op": "rename", "id": "app::law.source", "new_id": "app::law.citation"},
  {"op": "replace", "id": "app::law.status", "field": "values", "old": "active", "new": "in_force"},
  {"op": "delete", "id": "app::law.old_field"},
  {"op": "create", "type": "_field", "parent": "app::law", "id": "owner",
   "fields": {"kind": {"kind": "bare", "value": "string"}, "required": {"kind": "bare", "value": "true"}}}
]}
```

- `move` with `parent` defines the type inside another one, here as `app::law::duty`; with `file` it takes it out, to a new file. `rename` changes the name in the same place. `replace` in `values` or `role` gives another name to a value of an enum or to a role.
- The documents follow names and deleted fields in the same batch, and keep `_nid` and acknowledgements.
- What they cannot follow is left as `W-TYPE-STALE`, a warning that the preview lists by field: here, the documents without `owner`. Each group comes with its operation for `dall apply`, in `to_migrate[].ops` with `--json`: write what is `null` in it, and split its `where` if not all the documents take the same value. `{"ops": []}` lists again what is left. Do not invent the values: if the project does not say them, ask.
- `set`, `add` and `remove` change the attributes of a definition, such as `required` or `values`. You can also edit the file of the type by hand, with the same result. If you already gave a new name by hand, `rename` or `replace` with the old and the new one makes the documents follow.

## Acknowledge

Only when the task includes it, and after all the edits, because every edit changes hashes:

1. Run `dall context <ID>`. It marks with `[stale]` or `[missing]` the targets that are also pending, and shows the state of the tests.
2. Read what changed. If the document is no longer true, correct it first.
3. Acknowledge the `subtree_hash` you have just read, never one from a preview:

   ```bash
   dall ack REQ-1 --at h2_... --write
   dall ack REQ-1=h2_... DEC-1=h2_... --write      # several, in any order
   ```

`E-ACK-UNRESOLVED` means that an `@` in the text is not a node. Correct the ID or create the node. Use `--as-text @someone` only when it is clearly a name.

## Link tests to documents

`_test` in a document points to its evidence: a test, a file, a report, or a command. `[tests.<name>]` in `documentall.toml` declares each strategy, and the type of the document enables it with a `_check`. The document writes `"<target>"`, or `"<name>:<target>"` when its type has several strategies. Read the configuration table in `references/syntax.md` before adding a strategy.

`dall check --run` executes the programs that the project declares. Read `[tests.*]` before using it in a project you do not know.

A link says that the test proves what the document states. Never add, remove, or redirect one just to silence a diagnostic:

| Diagnostic | Do |
|---|---|
| `W-TEST-UNLINKED` (an error with `unlinked = "error"`) | A test has no document. `search` the behavior it proves. If a document describes it, `add` the test to its `_test`, correcting the text in the same batch if the behavior changed. If none does, create one. |
| `W-TEST-NOT-FOUND` | The test was renamed, moved, or deleted. `remove` the old target and `add` the new one. If the test is gone, review whether the document is still true. |
| `E-CHECK-TEST` | Its type or `status` requires evidence. Link a real test, or keep the previous status until there is one. |
| `W-TEST-FAILED`, `W-TEST-COVERAGE` | The evidence contradicts the document. Fix the code or the document. |
| `W-TEST-NO-RESULT`, `W-TEST-REPORT` | The report is missing, incomplete, or unreadable. Generate it again. |
| `E-TEST-INVALID` | No check of the type uses that strategy, or the target is malformed. |

## Other diagnostics

Most messages already say what is wrong and where. These need a decision:

| Diagnostic | Do |
|---|---|
| `W-ACK-MISSING`, `W-REF-STALE` | A review is pending. Report it, or follow [Acknowledge](#acknowledge) if the task includes it. |
| `W-ACK-VERSION` | An update of `dall` changed the hash of acknowledgements whose text did not change. Report it. `dall ack --migrate --write` renews them all without reading them; like any `ack`, only if the task asks for it. Never acknowledge them one by one. |
| `E-HASH-CONFLICT` | Somebody changed the node. Read it again, adapt the operation, and retry with the new hash. |
| `E-PROJECT-BUSY` | Another `dall` is writing. Retry. |
| `E-HASH-MISMATCH` | A document was edited by hand. It can be read, but nothing can be written. If that edit is wanted, run the command that the message gives, `dall fmt --write --rehash <file>`. If not, restore the file from version control. If you did not make the edit, ask. Never write the hash yourself. |
| `E-CHECK-*` | The document lacks something that its type requires, usually from some `status` on. Add it in the same batch or keep the previous status. |
| `E-REF-NOT-FOUND` | The target does not exist. Create it, or remove the reference, in the same batch. |
| `W-MENTION-UNRESOLVED` | Correct the ID, or write the text as code if it is not a node. |

- Exit codes: `0` success, `1` rejected by validation, `2` wrong usage or I/O. `apply`, `schema apply`, `fmt` and `ack` only write with `--write`, and only if the code is `0`.
- `--strict` turns warnings into errors, also pending acknowledgements. Use it only when the task or the project's CI requires it.
- `dall fmt --write` puts files in canonical format. `apply` already does it with those it writes, so you need it only after editing types by hand or when asked.

## References

- `references/syntax.md`: read it before defining or changing types, checks, or `documentall.toml`, when choosing a standard type, or when a syntax error or a hash change is not clear.
- `references/examples.md`: read it when you need a complete starting point: a type with a check, a document file, a batch that creates linked nodes, or a document that depends on an external file.
