# `dall apply` operations contract

Applies to `dall` 0.1.0. `dall apply --help` lists flags but does not expose the JSON payload format; this file records that contract. If `dall --version` differs, trust the binary's validation diagnostics and report drift. A complete self-contained ops example is in `examples.md`.

## Payload

The `--ops` input (default stdin, `-` for stdin, otherwise a project-relative file inside the resolved root) is strict JSON with unknown fields rejected:

```json
{
  "expect_revision": "sha256:...",
  "ops": []
}
```

- `expect_revision` is optional; `--expect-revision HASH` is an alternative. If the current project revision differs, the command fails without writing.
- Any operation except `create` accepts an optional `expect_hash`: the `local_hash` (`h1_`, the node's own texts and values) or the `subtree_hash` (`h2_`, also its references, children and what it points to) that `get` or `context` returned. If the node is another now, or is gone, the batch fails with `E-HASH-CONFLICT` without writing. It is compared with the project on disk, not with earlier operations of the batch. Prefer it to `expect_revision` when others may be editing: changes in other nodes do not get in the way. Without it, the last one to write wins.
- `--write` locks the project from before reading it until it has written, so simultaneous writers queue; after 5 seconds it fails with `E-PROJECT-BUSY` and can be repeated.
- Operations execute in order in memory. The complete candidate project is validated after all operations; any failure writes nothing.
- Without `--write`, `--dry-run` reports the planned changes without writing; it never creates files or directories. Exactly one of `--dry-run` or `--write` is required.
- `apply` never writes `_ack`. Nodes needing acknowledgement or holding stale acknowledgements are reported in `ack_needed` and `stale_acks` as findings; `changed` lists the nodes it points to that made each one stale.

## Value objects

Use these shapes for `value` in `set`/`add`/`remove` and for fields in `create`:

| Kind | Shape | Rules |
|---|---|---|
| String | `{"kind":"string","text":"..."}` or `{"kind":"string","value":"..."}` | Exactly one of `text`/`value`; single line only (no CR/LF). |
| Bare | `{"kind":"bare","value":"approved"}` | Must be a bare token: `[A-Za-z0-9_.+-]+` segments joined by `::`. |
| Prose | `{"kind":"prose","text":"..."}` | Normalized to LF; non-empty content ends with a newline. |
| Ref | `{"kind":"ref","id":"DEC-1","role":"constrained_by"}` | `id` required; `role` optional but must satisfy the field's role rules. |

Values are validated against the effective project schema (`dall schema --json`).

## Operations

| Op | Required fields | Optional fields | Semantics |
|---|---|---|---|
| `set` | `id`, `field`, `value` | — | Set or replace a non-`many` field; creates it if absent. Rejected for `many` fields. |
| `add` | `id`, `field`, `value` | — | Append a value to a `many` field, or set the first value of an absent non-`many` field. |
| `remove` | `id`, `field` | `value` | With `value`, remove exactly one matching occurrence (zero or multiple matches rejected). Without `value`, remove the whole field. |
| `create` | canonical `type`, unique `id`, and either `parent` or `file` | `fields`, `after`, `file` | Create a node with fresh `_nid` and materialized `_hash`, and generate needed built-in imports. With `parent`, create a child under that node (optional sibling `after`). Without `parent`, require a relative `.dall` file path that does not exist; missing directories are created on `--write`. `parent` and `file` are mutually exclusive. Never creates `_ack`. |
| `move` | `id`, `parent` | `after`, `position` | Move an existing child under `parent` at `position` `"start"`/`"end"` (default end) or after sibling `after`. Preserves subtree identity; rejects moves into self/descendants. |
| `rename` | `id`, `new_id` | — | Change the visible ID, preserve `_nid`, rewrite typed `@old` references and `@old` mentions in texts, recalculate `_hash`; rejects collisions. A document whose text changes needs to be acknowledged again. |
| `flag` | `id`, `flag` | — | Set `_flag` to the accepted review value, or clear it with explicit `null`. The `flag` key is mandatory. No hash changes. |
| `delete` | `id` | — | Delete the node and cascade descendants. Deleting a root removes its `.dall` file; deleting a file created earlier in the same batch cancels it. Surviving incoming typed references reject deletion unless removed/deleted in the same batch. Profile nodes cannot be deleted. |

## Effects on identity, hashes, and acknowledgements

- **Creation:** `create` generates a new random `_nid` and materialized `_hash`. A dry-run preview uses provisional identities/hashes for new nodes; the values materialized by `--write` differ. Never copy hashes/identities from a dry-run preview into source or acknowledgement commands. Re-read the node after `--write`.
- **Rename:** preserves `_nid` and retargets typed references to the new ID. Because the visible ID participates in `_hash`, the renamed node's `_hash` and derived `subtree_hash` change; its existing `_ack` becomes stale. Other nodes whose references were retargeted do not become stale solely from the ID rewrite because reference hashing uses the target's `_nid` and its content without the ID; those with rewritten mentions do.
- **Move/reorder:** changes children order or parentage, so affected parents' derived subtree hashes change and their acknowledgements may become stale.
- **Content edits:** `set`/`add`/`remove` and child changes recalculate `_hash` on touched nodes and propagate new subtree hashes to ancestors and, one hop away, to the nodes that refer to them or mention them; affected acknowledgements may become stale.
- **Delete:** removes the node/subtree (and possibly a file); surviving nodes that referenced it must be adjusted in the same batch.
- **Flag:** excluded from hashes; never stales an acknowledgement, though it changes the project revision.

## Reserved fields and errors

- Operations cannot modify `_nid`, `_hash`, `_ack`, or `_flag` through `set`/`add`/`remove`/`create` fields; use `flag` for the review flag and `ack` for acknowledgements.
- With `--strict`, validation warnings (including pending acknowledgements) make the command fail without writing; without it, the write proceeds and warnings are reported.
- Usage failures (invalid JSON, unknown keys, conflicting flags, ops path outside the root) fail without writing; inspect the JSON diagnostics or stderr and `dall apply --help`.
