# documentall

Structured, queryable, and verifiable documentation for humans and agents.

`documentall` stores requirements, acceptance criteria, decisions, processes, diagrams, obligations, contracts, risks, glossaries, evidence, and external sources as versioned `.dall` files. The CLI is `dall`: a local-first Rust binary with no database, lockfile, or network access. An optional viewer, embedded in the same binary, runs only on your machine.

## Install

```bash
cargo install documentall
dall --version
```

- Package name: `documentall`
- Executable: `dall`
- Rust: 1.85+

## Why documentall

- **Structured documents:** every document is a typed node with fields, children, and validated references.
- **Declarative profiles in `.dall`:** define types, fields, namespaces, composition, local types, and coverage rules without a separate schema language; several definitions may share one `.dall` file.
- **Explicit identity and hashes:** every document node carries `_nid` (128-bit random identity) and `_hash` (128-bit local semantic hash).
- **Anti-rot acknowledgements:** a derived subtree hash `h2_` covers content, children, and outgoing references; `_ack` records the hash a reader accepted, with no lockfile.
- **Typed internal references:** `@ID` links are validated on every load, query, and edit.
- **Traceable external sources:** snapshots, digests, and validity dates are checked locally.
- **Canonical format and semantic edits:** a single canonical serializer (`fmt`) and ID-based operations (`apply`).
- **Agent-friendly CLI:** deterministic output and a uniform `--json` envelope.

## Quick start

Create `documentall.toml`:

```toml
name = "my-docs"
```

Create a `.dall` document using the embedded standard library:

```text
use _std::docs::fr

_std::docs::fr FR-1 {
  _nid: n_0123456789abcdef0123456789abcdef
  _hash: h1_0123456789abcdef0123456789abcdef
  statement: ```
The system exports a report as CSV.
```
  status: draft
  title: "Export reports"
}
```

`_nid` and `_hash` are explicit in the source. Structure your project, then validate and format it:

```bash
dall --root . check
dall --root . check --strict --json
dall --root . fmt --check
dall --root . get FR-1 --json
```

## Core commands

| Command | Purpose |
|---|---|
| `dall check [paths...]` | Validate syntax, profile, identity/hashes, references, sources, and coverage. |
| `dall get <ID>` | Inspect a node with identity, hashes, fields, children, and source status. |
| `dall refs <ID>` | Outgoing and incoming typed references, inverses, mentions, and linked sources. |
| `dall impact <ID>` | Find dependents of a node. |
| `dall context <ID>` | Produce deterministic minimal context within an optional byte budget. |
| `dall trace --gaps` | Report coverage gaps required by the profile. |
| `dall sources` | Report derived status of external sources. |
| `dall schema --json` | Inspect the effective profile. |
| `dall fmt --check\|--write` | Check or rewrite canonical `.dall` files. |
| `dall apply --dry-run\|--write` | Apply semantic operations (`set`, `add`, `remove`, `create`, `move`, `rename`, `flag`, `delete`). |
| `dall ack <ID> --at <h2_...>` | Record acknowledgement of a node at its current subtree hash. |
| `dall view [--edit]` | Browse the model in a local viewer; `--edit` allows previewed changes. |
| `dall export --jsonl\|--html [DIR]` | Export the versioned read model, or a read-only static viewer folder (named `DIR`, or after `documentall.toml` when omitted). |

Global flags: `--root DIR`, `--json`, `--strict`, and `--as-of YYYY-MM-DD`.

Exit codes: `0` success, `1` domain rejection, `2` usage or I/O error.

## Documentation

Read the published documentation online at <https://uselessscat.github.io/documentall/>.

Full reference and architecture notes live in the repository under [`docs/`](https://github.com/uselessscat/documentall/tree/main/docs), documented with `documentall` itself (`dall --root docs check --strict`).

## Viewer development

The viewer lives in `viewer/` and its build is committed, so building or installing `dall` never needs Node. To change it, see [`viewer/README.md`](https://github.com/uselessscat/documentall/blob/main/viewer/README.md).

## Status

Tier 0 implementation plus language/profile v2 and inline anti-rot (`h2_`/`_ack`) are implemented, as well as the versioned export and the local viewer/editor. Diagrams are queryable model nodes; rendering, MCP, and SQLite are planned for later tiers.

## License

MIT
