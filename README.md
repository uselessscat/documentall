# documentall

Structured, queryable, and verifiable documentation for humans and agents.

`documentall` stores requirements, acceptance criteria, decisions, processes, diagrams, obligations, contracts, risks, glossaries, evidence, and external sources as versioned `.dall` or `.dall.yml` files. The CLI is `dall`: a local-first Rust binary with no database, lockfile, or network access. An optional viewer, embedded in the same binary, runs only on your machine.

## Install

```bash
cargo install documentall
dall --version
```

- Package name: `documentall`
- Executable: `dall`
- Rust: 1.89+

## Why documentall

- **Structured documents:** every document is a typed node with fields, ordered children, and validated references. A child may be nested or stored as a separate root linked by `_child: @ID`.
- **Declarative profiles in `.dall`:** define types, fields, namespaces, composition, local types, and the checks of each type without a separate schema language; several definitions may share one `.dall` file.
- **Explicit identity and hashes:** every document node carries `_nid` (128-bit random identity) and `_hash` (128-bit local semantic hash).
- **Anti-rot acknowledgements:** a derived subtree hash `h2_` covers content, children, and what the node refers to or mentions, one hop away; `_ack` records the hash a reader accepted, with no lockfile.
- **Tests tied to documents:** the reserved word `_test` points to the tests, results, coverage, linters or files that support a document. A test without a document is a finding, and changing a test makes its document stale. No markers in the code.
- **Typed internal references:** `@ID` links are validated on every load, query, and edit, and renaming a node updates its mentions in prose. An `@` that is not a node is reported until someone accepts it as text (`review ack --as-text`); in `code`, `@` means nothing.
- **Canonical format and semantic edits:** a single canonical serializer (`fmt`) and ID-based operations (`apply`).
- **Agent-friendly CLI:** deterministic output and a uniform `--json` envelope.

## Quick start

Create `documentall.toml`:

```toml
name = "my-docs"
```

New documents are created as `.dall`, or as `.dall.yml` with `format = "yaml"` in `documentall.toml`; their path goes without the extension. The same project can load documents in both formats. Declare types in `.dall` files.

Define your own types, or import common ones from the embedded standard library, which is only a set of definitions ready to use. To add fields to one, compose your own type from it (`_type my::fr + _std::docs::fr`): it is accepted wherever the original is. A `.dall` document looks like this:

```text
use _std::docs::fr

_std::docs::fr FR-1 {
  _hash: h1_0123456789abcdef0123456789abcdef
  _nid: n_0123456789abcdef0123456789abcdef
  statement: ```
The system exports a report as CSV.
```
  status: draft
  title: "Export reports"
}
```

`_nid` and `_hash` are explicit in the source and written by the tool: create documents with `dall apply`, not by hand. Then validate and format:

```bash
dall --root . check
dall --root . check --strict --json
dall --root . fmt
dall --root . get FR-1 --json
```

To tie documents to their evidence, declare strategies in `documentall.toml`:

```toml
[tests.unit]
kind = "code"        # also: file, url, command, junit, lcov
root = ".."
paths = ["src", "tests"]
unlinked = "error"   # a test without a document fails the check; default "warning"

[tests.lint]
kind = "command"     # any program: exit code 0 accepts the target
command = ["./lint.sh", "{target}"]
```

A type says with a `_check` which ones its documents use and when it asks for them, and a document says what to look at:

```text
_type requirement {
  _field status {
    kind: enum
    values: draft
    values: done
  }

  _check done_has_test {
    strategy: unit
    when_field: status
    when_value: done
    message: "What is done has a test"
  }

  _check lint {
    strategy: lint
    optional: true
  }
}
```

```text
requirement R-1 {
  _test: "unit:src/math.rs::adds"
  _test: "lint:src/math.rs"
  status: done
}
```

`dall check` then reports every test that no document links, and fails with `unlinked = "error"` or `--strict`: a new test needs its document. Rust and JavaScript or TypeScript tests are recognized. Programs only run with `dall check --run`.

A check can also ask for a field (`strategy: field`), a child (`child`) or a reference from other documents (`incoming`), always or only at a stage. A document that does not meet one is unfinished, not broken: it can still be read.

## Core commands

| Command | Purpose |
|---|---|
| `dall check [paths...]` | Validate syntax, profile, identity/hashes, references, sources, the checks of each type, and `_test`; `--summary` only counts the warnings, `--strict --allow-pending` fails with everything but pending reviews, and `--run` also executes the programs of the project that check it. |
| `dall search [QUERY]...` | Find nodes by ID or text, with typos allowed; `--match related` also lists partial matches, `--field` looks only in one field, and `--id 'FR-*'`, `--type`, `--folder`, `--parent` and `--without` choose the documents. |
| `dall get <ID>` | Inspect a node with identity, hashes, fields, children, and source status. |
| `dall refs <ID>` | Outgoing and incoming typed references, inverses, and mentions. |
| `dall impact <ID>` | Find dependents of a node. |
| `dall context <ID>` | Produce deterministic minimal context within an optional byte budget. |
| `dall trace` | List the checks that documents do not meet. |
| `dall schema list` | Names and labels of the types that the project uses. |
| `dall schema get [TYPE...]` | Fields, children, roles, and checks of some types, or of all of them. |
| `dall schema template TYPE` | Start an editable `create` batch with typed placeholders for all effective fields. |
| `dall schema apply [--write]` | Rename, move, delete or edit types, fields and their values, and change their documents with them. What somebody has to decide stays as `W-TYPE-STALE`, with its operation for `dall apply`. |
| `dall fmt [--write]` | Check or rewrite canonical `.dall` and `.dall.yml` files; `--rehash` accepts those edited by hand. |
| `dall resolve [--write]` | After a Git merge, settle the conflicts that are only in `_hash` and `_ack`. |
| `dall apply [--write]` | Apply semantic operations by ID, or on all the documents of a `where` (`set`, `add`, `remove`, `replace`, `create`, `move`, `rename`, `retype`, `flag`, `delete`). |
| `dall apply --summary` | Count changes and reviews before and after a batch, without printing the diff. |
| `dall review list` | Find pending reviews by status, flag or document filters. |
| `dall review explain ID` | See the current obligation, saved hash and pending dependencies. |
| `dall review ack <ID> --at <h2_...> [--write]` | Record a completed review. `dall review ack --migrate` previews renewal of earlier hash versions. |
| `dall export --select id,title,file,hash` | Project filtered nodes into one JSON row per node. |
| `dall view [--edit]` | Browse the model in a local viewer; `--edit` allows previewed changes. |
| `dall export [--html [DIR]]` | Export the read model as JSON Lines, whole or with the filters of `search`, or a read-only static viewer folder (named `DIR`, or after `documentall.toml` when omitted). |

`apply`, `schema apply`, `fmt`, `resolve` and `review ack` only show what they would write; `--write` writes it.

Use `move` with `parent` to embed a document, or with `file` to make it independent. With `external: true`, `parent` keeps its physical file and `file` keeps its logical parent and order. A file can hold several roots. Deleting a node removes its entire subtree across files; only empty files disappear.

Global flags: `--root DIR`, `--from FILE`, `--json`, and `--strict`.

`--from` reads the output of `dall export` instead of a project, or the standard input with `-`. An exported site has it in `export.jsonl`, so its documents can be asked without cloning anything:

```bash
curl -s https://uselessscat.github.io/documentall/export.jsonl | dall --from - search hash
```

It answers `get`, `search`, `refs`, `impact`, `context`, `trace`, `schema list`, `schema get`, `review list`, and `review explain`.

Exit codes: `0` success, `1` domain rejection, `2` usage or I/O error.

## Documentation

Read the published documentation online at <https://uselessscat.github.io/documentall/>.

Full reference and architecture notes live in the repository under [`docs/`](https://github.com/uselessscat/documentall/tree/main/docs), documented with `documentall` itself (`dall --root docs check --strict`).

The [standard library index](https://github.com/uselessscat/documentall/blob/main/docs/user/syntax/standard-library.dall) links each `_std::docs` type to its requirement, reference sources, and tested schema.

## Viewer development

The viewer lives in `viewer/` and `dall` embeds its build. The published crate has it, so installing `dall` never needs Node; in a clone of the repository, run `just setup-viewer build-viewer` before `cargo build`. To change it, see [`viewer/README.md`](https://github.com/uselessscat/documentall/blob/main/viewer/README.md).

## Releasing

Version bumps are validated against a target branch using the `version:*` labels (`version: major`, `version: minor`, `version: patch`, `version: pre-release`). Pull requests targeting `main` require one of those labels; other branches do not.

```bash
# Validate locally with an explicit change type
./scripts/version.sh --target-branch main --type minor

# Validate from labels (a missing version label fails by default)
./scripts/version.sh --target-branch main --labels "version: minor,bug"

# Validate and create the release tag (commit the bump first)
./scripts/version.sh --target-branch main --type minor --create-tag true
```

`.github/workflows/version.yml` runs the same script on pull request events, deriving the change type from the PR's version label. When a push to `main` changes the version in `Cargo.toml`, `.github/workflows/tag.yml` creates and pushes the matching `v<version>` tag.

## Status

The language, the inline anti-rot (`h2_`/`_ack`), the evidence of `_test`, the export and the local viewer/editor are implemented. What may come next is in [`docs/ideation/ideas/`](https://github.com/uselessscat/documentall/tree/main/docs/ideation/ideas), as ideas with status `proposed`.

## License

MIT
