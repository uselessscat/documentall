---
name: documentall
description: Use when a repository contains `.dall` files or `documentall.toml`, or when asked to inspect, validate, format, or edit documentall content with the `dall` CLI. Not for generic Markdown documentation or other documentation tools.
---

# documentall (`dall`)

Install from crates.io with `cargo install documentall`; the executable is `dall`. documentall stores structured documentation in versioned `.dall` files: typed nodes with fields, children, validated references, identity/content hashes, and inline acknowledgements.

## Core rules

- Never hand-edit `_nid`, `_hash`, or `_ack`. Create nodes with `dall apply create`, change content with `dall apply`, and acknowledge only when that is part of the task.
- The installed CLI is authoritative for its version:
  - flags and usage: `dall --help` and `dall <command> --help`;
  - effective project profile (types, fields, children, roles, checks, limits): `dall schema --json`. Standard `_std` types that nothing uses are not listed: they are only common definitions ready to import, so prefer the types that the project already has;
  - validation and diagnostics: `dall check --json`.
- Contracts that `--help` and `schema` do not expose live in versioned references: `references/apply-operations.md`, `references/syntax.md`, and `references/viewer-http.md`. Check `dall --version`; if a reference differs from the binary, trust the binary and report the drift.

## Resolve the project root first

A repository can contain several documentall projects, each identified by its own `documentall.toml`. Resolve the root that owns the target file by walking upward from that file (or from the current directory when no file was given). Then either run every command with that directory as the working directory, or pass `--root DIR` on each invocation; the tool's default root is the current directory. Do not assume the current directory is the project root without checking.

```bash
# Set target to the .dall file being inspected or edited, or to "." for the cwd.
target="path/to/file.dall"
dir="$(cd "$(dirname "$target")" && pwd)"
while [ "$dir" != "/" ] && [ ! -f "$dir/documentall.toml" ]; do
  dir="$(dirname "$dir")"
done
if [ ! -f "$dir/documentall.toml" ]; then
  echo "no documentall.toml found above $target" >&2
  exit 1
fi
cd "$dir"
```

The commands below assume the working directory is the project root (the directory containing `documentall.toml`). If your harness cannot change directory, add `--root "$dir"` to each command. All path arguments (`--ops`, validation scopes, and `apply create` `file`) are relative to that root and must stay inside it. If an ops file lives outside the project root, pipe it through stdin with `--ops -`.

## Workflow

1. **Orient.** Read `documentall.toml`, the target `.dall` files, and nearby files for local conventions. Then query the installed CLI:

   ```bash
   dall --help
   dall check --json
   dall schema --json
   ```

   Use the current diagnostics and the effective schema instead of assuming type names, fields, enum values, roles, child rules, or checks.

2. **Read and investigate.** Use JSON queries on the resolved root:

   ```bash
   dall search <words> --json
   dall context <ID> --json
   dall get <ID> --json
   dall refs <ID> --json
   dall impact <ID> --json
   ```

   When you do not know the ID, start with `search` instead of grepping the files: it ranks the nodes, accepts typos and returns where the words are. With no results, look at `counts.related` and repeat with `--match related`, or try other words, since it does not know synonyms. Narrow it with `--id 'FR-*'`, `--field title`, `--kind` or `--folder`. Then read what it finds with `context`.

   Use `context` or `get` to read a node and obtain its current hashes. Use `refs` and `impact` before rename or delete. Use `trace --gaps --json` to list what documents still lack.

3. **Edit: preview, review, then write.** Put semantic operations in a strict JSON file (format and semantics in `references/apply-operations.md`) and preview them:

   ```bash
   dall apply --dry-run --ops ops.json --json
   ```

   Review the reported diff, diagnostics, impact, and acknowledgement findings. Dry-run previews for newly created nodes use provisional identities/hashes and never create files or directories. When the preview is correct, write. Put in each operation the `expect_hash` of the node you read, so that you never overwrite what somebody else changed since:

   ```bash
   dall apply --write --ops ops.json --json
   ```

   On `E-HASH-CONFLICT`, read that node again, reconcile the operation, and retry. `--expect-revision` is stricter: it fails if anything in the project changed. On `E-PROJECT-BUSY`, retry. `apply` never writes `_ack`.

4. **Acknowledgements are task-dependent.** Pending or stale acknowledgements (`ack_needed`, `stale_acks`, warnings in `check --json`) are findings to report; do not acknowledge automatically. Run `dall ack` only when the user's task includes accepting the reviewed state. If so, always re-read the node after `--write` to get the current `subtree_hash` (preview hashes are not the written ones), then acknowledge exactly that hash:

   ```bash
   dall context <ID> --json
   dall ack <ID> --at <current_subtree_hash> --json
   ```

   A node also becomes stale when something that it refers to or mentions changes: `context` summarizes each target and its state. Read what changed, correct the document if it is no longer true, and only then acknowledge it.

   `E-ACK-UNRESOLVED` means that an `@` of the text is not a node. Correct a misspelled ID or create the missing node; use `--as-text @someone` only for what is clearly a name, and ask if you do not know. Never use it to get past the error.

   Check `dall ack --help` for batch form and limits. A stale or invented hash fails and writes nothing. If acknowledging is out of scope, leave the stored value untouched and include the pending/stale findings in your report.

5. **Verify.** Check canonical formatting only when formatting is relevant or requested, then run validation:

   ```bash
   dall fmt --check --json
   dall check --json
   ```

   `fmt --write` rewrites non-canonical files after validating them; use it when the task includes formatting. Treat validation errors as failures. Treat warnings, pending acknowledgements, unmet checks, and source findings as reported findings. Use `--strict` only when the task or acceptance criteria require zero warnings; even then, do not acknowledge outside the scope just to make strict mode pass.

## Tests and their documents

The reserved word `_test` ties a document to its evidence. `documentall.toml` declares strategies (`[tests.<name>]`), a type says which ones its documents use (`_check <name> { strategy: ... }`), and a document only writes the target: `_test: "src/math.rs::adds"`, or `"<name>:<target>"` when its type has several. Edit it with the `add` and `remove` operations, as a repeatable field. See `references/syntax.md` for the kinds.

- Strategies of kind `command` execute programs that the project declares, and only `dall check --run` does it. Read `[tests.*]` in `documentall.toml` before using `--run` in a project that you do not know.
- `W-TEST-UNLINKED` (a new test; an error of `check` if its strategy says `unlinked = "error"`): find the document that describes that behavior (`check --json` gives the exact name of the test; search the IDs and the text of the documents) and read it with `context`. If it is right, `add` it to its `_test`; if the behavior changed, correct the document in the same batch; if no document describes it, create one. Never link a test to an unrelated document just to silence the finding.
- `W-REF-STALE` on a document whose test changed: `context` says where its tests are. Read both, correct the one that is wrong, and acknowledge only if the task includes it.
- `W-TEST-NOT-FOUND` (a renamed, moved or deleted test): `remove` the old name and `add` the new one, or review whether the document is still true if the test is gone.
- `E-CHECK-TEST`: the project asks for evidence at that stage, usually when `status` says that it is implemented. Link the test, or leave the previous status until it exists; never invent a link.
- `W-TEST-FAILED`, `W-TEST-COVERAGE`, `W-TEST-NO-RESULT`: the evidence does not support the document. Fix the code or the document, or produce the report again; never remove the link to silence it.

## Failure handling

- Read the command's JSON `diagnostics`: fix the reported `file`/`line`/`column`/`node`/`field` and message, then re-run preview or validation. `check --json` is the main feedback loop.
- If a type, field, enum value, role, target, child rule, or source defect is reported, compare against `schema --json` and `check --json`; do not guess or suppress.
- If formatting fails, run `fmt --write` when formatting is allowed.
- If a hash or identity is inconsistent, never patch it by hand: restore from version control or let `apply` edit/rematerialize the node; create new nodes through `apply create`.
- If a reference fails, confirm the target exists and its type/role is allowed; fix or remove references within the same batch. Cycles in acyclic references are rejected.
- If the task requires acknowledgement after a change, remember that content, child order, moves, deletes, and rename change hashes: re-read the affected node after writing before using `subtree_hash`.
- Exit codes: `0` success, `1` domain rejection, `2` usage or I/O error. Always check both the exit code and `ok`/`diagnostics` in JSON mode.

## References

Load only the reference needed for the current task:

- Read `references/syntax.md` when reading or writing `.dall` source or defining profile types and their checks; it records the profile grammar and document syntax that `schema --json` does not enumerate.
- Read `references/apply-operations.md` when preparing or reviewing `dall apply` operations; it records the JSON ops contract that `apply --help` does not expose.
- Read `references/viewer-http.md` only when integrating with or debugging the local viewer's HTTP API; routes are not shown by `--help`.
- Read `references/examples.md` for self-contained, validated starting examples per case.
