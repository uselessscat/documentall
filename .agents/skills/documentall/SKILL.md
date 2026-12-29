---
name: documentall
description: Reads, searches, edits, validates, and acknowledges structured documentation stored in `.dall` or `.dall.yml` files with the `dall` CLI. Use when a repository contains `.dall` or `.dall.yml` files or `documentall.toml`; when asked to find, create, change, rename, or delete requirements, decisions, or other documentall nodes, define their types and checks, or link tests to documents; or when `dall` reports a diagnostic such as `W-TEST-UNLINKED`, `W-REF-STALE`, or `E-HASH-MISMATCH`. Also for Spanish requests such as "documenta esto en documentall", "actualiza el requisito", or "arregla el dall check". Not for generic Markdown documentation or other documentation tools.
---

# documentall (`dall`)

A documentall project is a tree of `.dall` files, or `.dall.yml` in YAML, holding typed nodes: fields, children, and references (`@ID`) to other nodes. The tool stores in each node an identity (`_nid`), a content hash (`_hash`), and, when somebody has reviewed it, an acknowledgement (`_ack`) of the exact state they read.

Install with `cargo install documentall`; the executable is `dall`.

## Core rules

1. **Change documents only through `dall apply`.** It maintains `_nid` and `_hash`, and validates the whole project before writing. Editing a document by hand breaks its hash, and that blocks every edit of the project. Only `documentall.toml` and type definitions (files whose roots are `_type`) are edited by hand.
2. **Acknowledge only when explicitly asked.** `_ack` states that somebody reviewed the node at the exact hash read. Otherwise leave it pending and report the counts. `--strict` failing is never permission to acknowledge.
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

- Without the project, the same reads work on its export: `dall --from docs.jsonl context REQ-1`, or `--from -` for the standard input. A published viewer has that file in `export.jsonl`, next to its `index.html`. Download it once and ask it; do not read it whole. It cannot be edited.
- Read without `--json`, unless you need to parse. The node is in `.data.node`, and `fields` is a list with one item for each value:

  ```bash
  dall get REQ-1 --json | jq -r '.data.node | .subtree_hash, (.fields[] | select(.field == "status") | .value.value)'
  ```

- Only `dall check` lists every diagnostic. The other commands give those of what you asked for, and count the rest by code (`omitted_diagnostics` in JSON). In a project with many pending reviews, use `dall check --summary`: errors in full, warnings as counts.
- Use `search` instead of grep. It does not know synonyms: if nothing appears, add `--match related` or try other words. `--field title` looks only in a field.
- To choose documents, `search`, `export` and the `where` of `apply` have the same filters: `--id 'FR-*'`, `--type <type>`, `--folder`, `--parent <ID>`, and `--without <field>`, for what a type still has to say. To read many in full, `dall export --type <type>` gives one JSON line each; do not export the whole project to filter it yourself.
- `dall export --select id,title,file,hash` gives one row per match. Plain JSON lines stay on stdout or go to `--out`, with diagnostic counts on stderr. With `--json` and no output format option, read `data.records` and `diagnostics` in the envelope.
- `schema` is long. List the types, then read the one you need:

  ```bash
  dall schema list
  dall schema get app::req      # or `req`, if only one type is called like that
  dall schema template app::req # editable {"ops":[...]}; fill nulls, omit unused optional fields
  ```

  Prefer the types that the project already uses. The list omits the standard `_std::docs` types that nothing uses, but `dall schema get <type>` shows them too; `references/syntax.md` lists them.

## Edit

1. **Read** the nodes you will change with `context`. For bulk operations, use filtered `export --select` to read the relevant fields and hashes together. Keep the `revision` from `--json`. Check dependencies with `impact` before renaming or deleting.
2. **Write the operations** as JSON in a temporary file outside the repository:

   ```json
   {"ops": [
     {"op": "set", "id": "REQ-1", "expect_hash": "h1_...", "field": "status",
      "value": {"kind": "bare", "value": "approved"}}
   ]}
   ```

3. **Preview** and read the diff and the diagnostics:

   ```bash
   dall apply --ops /tmp/ops.json --summary  # first, for a large batch
   dall apply --ops /tmp/ops.json
   ```

   The preview does not write. In JSON, `diagnostics` gives new findings and `omitted_diagnostics` counts existing ones. `--summary` keeps those fields and replaces the diff and document lists with counts. Review counts are separate from diagnostic counts, and `data.to_migrate` counts migration work that remains.

4. **Write** the same file, adding `--write`. New nodes get other `_nid` and hashes than in the preview.
5. **Verify** with `dall check --summary`. Compare it with the preview and report the problems or reviews left pending.

A batch is all or nothing. Operations run in order and the project is validated at the end, so one batch can create nodes that refer to each other or change a status together with what that status requires. Use `--strict` when the candidate must pass all checks and have no pending warnings. Without `--strict`, an accepted structural edit can leave an unmet check with severity `error`; `ok` describes the batch, and `dall check` evaluates the resulting project.

### Operations

| `op` | Keys (`?` = optional) | Effect |
|---|---|---|
| `set` | `id`, `field`, `value` | Sets or replaces a field that is not `many`. |
| `add` | `id`, `field`, `value` | Appends a value to a `many` field or to `_test`, or sets an absent field. |
| `remove` | `id`, `field`, `value?` | Removes the one value that is equal to `value`, or the whole field without it. |
| `replace` | `id`, `field`, `old`, `new`, `all?` | Changes a piece of a text without sending the rest, or the whole value of what is not a text. A reference keeps its role. If one text has `old` several times, give more of it, or `"all": true`. |
| `create` | `type`, `id`, `fields?`, `children?`, `parent` or `file` | Create a node. `children` lists IDs of existing parentless roots, in order. |
| `move` | `id`, `parent` or `file`, `external?` | Change placement while preserving `_nid`. With `parent`, both `move` and `create` accept `after` (sibling ID) or `position` (`start`, `end`), default last. |
| `rename` | `id`, `new_id` | Changes the ID and rewrites all its references and mentions. |
| `retype` | `id`, `type`, `fields?` | Changes the type of a node, which keeps its `_nid`. `fields` says where each field goes: `{"owner": "author", "notes": null}`, where `null` drops it. In the same batch, `set` what the new type asks for. |
| `flag` | `id`, `flag` | Marks the node for review with `"suspicious"`, or clears the mark with `null`. |
| `delete` | `id` | Deletes all descendants across files and removes only files left empty. Move out anything you need to keep and remove incoming references first. |

- `type` is the full name (`_std::docs::fr`, not `fr`). Imports are added for you.
- When the same change applies to every match, use `where` instead of `id` (except for `create`, `rename` and moves to a file):

  ```json
  {"op": "set", "where": {"type": "app::req", "without": "owner"}, "field": "owner",
   "value": {"kind": "string", "value": "platform"}}
  ```

  Its keys are the filters of `search` (`id`, `type`, `folder`, `parent`, `without`), each one a text or a list. The preview says how many documents matched and how many change: check that it is what you expected. `expect_hash` does not go with it; use `expect_revision`, next to `ops`, with the `revision` of a previous `--json` answer.
- A value of `fields` in `create` can be a list, for a `many` field.
- `replace` also changes one value of a `many` field in its place, when it is not a text or you give the whole text.
- `file` is relative to the root (`docs/REQ-1`). New files use `.dall`, or `.dall.yml` with `format = "yaml"`. An existing document file accepts more roots and keeps its format, also when the path starts with `./` or omits the extension. A path vacated in the batch is available for reuse.
- `expect_hash` is accepted by every operation with an `id` except `create`, and rejects the batch if the node on disk is not the one you read. Always send it: without it, you overwrite what others changed in the meantime. `h1_` covers the node's own fields; use `h2_` when you relied on its references, tests, or children.

### Choose by intent

| Intent | Operation |
|---|---|
| Embed a node or reorder an embedded child | `move` with `parent` and optional placement |
| Attach or reorder while keeping the source file | `move` with `parent` and `external: true` |
| Store a child separately without changing the hierarchy or review hash | `move` with `file` and `external: true` |
| Make a node independent | `move` with `file` |
| Add a container around existing roots | `create` with ordered `children`; for children already owned, `create` then `move` |
| Remove a container and keep its contents | `move` its children out in order, then `delete` the empty container |
| Rename or relocate many nodes according to a naming rule | `export --select id,title,file,hash` with filters; compute each `new_id` or `file` externally and send explicit operations in one batch |

Use `--parent` for logical ownership, `--folder` for storage. For a computed batch guard the source revision, check collisions and inspect `apply --summary` before writing. See [examples](references/examples.md). The CLI takes final values; a script generating operations is appropriate when values differ. Never edit the files from that script.

`move`, `retype`, `delete` and schema changes can leave migration work on existing documents. Retyping a reference target can leave its referrers with type mismatches too. Inspect `to_migrate`, `W-TYPE-STALE` and unmet checks. New documents and explicit field edits must be valid; missing targets, cycles and multiple parents block writing. In a rejected batch, inspect the node, field and `details`. Use `diagnostics[].operation` (one-based index) when the diagnostic identifies its operation.

### Values

Values are written as `get` and `export` give them, so what you read can be pasted. The `kind` of a value depends on the `kind` of the field in `schema`:

| Kind of field | Value |
|---|---|
| `string`, `asset` (path from the root), `external` (URL) | `{"kind": "string", "value": "One line"}` |
| `prose` | `{"kind": "prose", "value": "Several\nlines"}` |
| `enum`, `bool`, `number`, `date` (`YYYY-MM-DD`), `scalar` | `{"kind": "bare", "value": "approved"}` |
| `ref` | `{"kind": "ref", "id": "DEC-1", "role": "constrained_by"}`. `role` is mandatory if the field declares roles, and forbidden if not. |
| `_test` | `{"kind": "string", "value": "src/math.rs::adds"}` |

After `rename`, current acknowledgements stay in force. A change of parent or order can make reviews stale. A storage-only change preserves the logical tree and its `h2_`.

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
- What the documents cannot follow appears as `W-TYPE-STALE`, grouped by type, field and code in `to_migrate`. For groups with suggested operations in `to_migrate[].ops`, fill the `null` values and split the `where` if documents need different values. `{"ops": []}` lists pending type migrations. If the project does not supply the values, ask.
- `set`, `add` and `remove` change the attributes of a definition, such as `required` or `values`. You can also edit the file of the type by hand, with the same result. If you already gave a new name by hand, `rename` or `replace` with the old and the new one makes the documents follow.

## Review

`dall review list` accepts the document filters plus `--stale`, `--missing` and `--suspicious` (union). Entries marked `outdated` count as stale. `dall review explain ID` shows the review obligation, current hash, resolved dependencies and unresolved mentions. Consult the Git diff to see what changes.

### Acknowledge

Only when the task includes it, and after all the edits, because every edit changes hashes:

1. Run `dall context <ID>`. It marks with `[stale]` or `[missing]` the targets that are also pending, and shows the state of the tests.
2. Read what changed. If the document is no longer true, correct it first.
3. Acknowledge the `subtree_hash` you have just read, never one from a preview:

   ```bash
   dall review ack REQ-1 --at h2_... --write
   dall review ack REQ-1=h2_... DEC-1=h2_... --write      # several, in any order
   ```

`E-ACK-UNRESOLVED` means that an `@` in the text is not a node. Correct the ID or create the node. Use `--as-text @someone` only when it is clearly a name.

## Work in parallel branches

After `git merge` or a rebase step, before anything else:

```bash
dall resolve            # shows it; --write settles the conflicts that are only of `_hash` and `_ack`
dall check --strict --allow-pending   # everything right, reviews aside
```

- `E-CONFLICT-CONTENT` means that both sides changed the same text. Read the two versions and write what the document must say, or ask if they contradict each other. Keep one `_hash` and one `_ack` of those that there are, and run `dall resolve --write` again; if no marks are left, `dall fmt --write --rehash <file>`.
- In stacked branches, "main branch" below means the branch that receives yours. If that one was squashed, use `git rebase --onto <base> <last commit of it that you had>` instead of merging: otherwise its changes conflict with themselves.
- Never choose an `_ack` by hand nor acknowledge to finish a merge: a stale one is the right result.
- A pending review is not of your branch if the main branch has the same node (`nid`) pending with the same `subtree_hash`. Leave it and do not report it as yours. `dall export --select id,nid,subtree_hash,ack_status` in a checkout of each branch gives both lists. Any other was caused by your changes, also in documents that you did not edit: report it, or review it if the task includes it.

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
| `W-ACK-VERSION` | Report it. `dall review ack --migrate` previews renewal of earlier hashes that still match. Write only with explicit permission. |
| `E-HASH-CONFLICT` | Somebody changed the node. Read it again, adapt the operation, and retry with the new hash. |
| `E-PROJECT-BUSY` | Another `dall` is writing. Retry. |
| `E-CONFLICT-CONTENT` | A merge left a conflict that somebody has to decide. See [Work in parallel branches](#work-in-parallel-branches). |
| `E-HASH-MISMATCH` | A document was edited by hand. It can be read, but nothing can be written. If that edit is wanted, run the command that the message gives, `dall fmt --write --rehash <file>`. If not, restore the file from version control. If you did not make the edit, ask. Never write the hash yourself. |
| `E-CHECK-*` | The document lacks something that its type requires, usually from some `status` on. Add it in the same batch or keep the previous status. |
| `E-REF-NOT-FOUND` | The target does not exist. Create it, or remove the reference, in the same batch. |
| `W-MENTION-UNRESOLVED` | Correct the ID, or write the text as code if it is not a node. |

- Exit codes: `0` success, `1` rejected by validation, `2` wrong usage or I/O. `apply`, `schema apply`, `fmt`, `resolve` and `review ack` only write with `--write`, and only if the code is `0`.
- `--strict` turns warnings into errors, also pending acknowledgements. Use it only when the task or the project's CI requires it. `check --strict --allow-pending` leaves pending reviews as warnings.
- `dall fmt --write` puts files in canonical format. `apply` already does it with those it writes, so you need it only after editing types by hand or when asked.

## References

- `references/syntax.md`: read it before defining or changing types, checks, or `documentall.toml`, when choosing a standard type, or when a syntax error or a hash change is not clear.
- `references/examples.md`: read it when you need a complete starting point: a type with a check, a document file, a batch that creates linked nodes, or a document that depends on an external file.
