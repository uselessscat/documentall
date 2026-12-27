# `.dall` syntax, types, and configuration

Complete files are in `examples.md`.

## Contents

- [Files](#files)
- [Values](#values)
- [Imports and type names](#imports-and-type-names)
- [Standard types](#standard-types)
- [Define a type](#define-a-type)
- [Checks](#checks)
- [Configuration: `documentall.toml`](#configuration-documentalltoml)
- [Reserved fields and hashes](#reserved-fields-and-hashes)

## Files

```text
file  := use* node+
use   := "use" name ("as" alias)?
node  := type ID "{" (field | node)* "}"
field := key ":" value
```

- A file holds either type definitions (roots `_type`) or documents, never both. It can have several roots.
- A document may mix nested children and `_child: @ID` in one ordered sequence. In YAML, use `- _child: ID` in `children`. The child is stored as a physical root. It has exactly one logical parent, even across files. Missing IDs, repeated placements and containment cycles are errors. `_child` accepts no role and is managed through `create` and `move`.
- Every `.dall` and `.dall.yml` file under the root is loaded, in any folder, except in `target`, `node_modules`, and those starting with `.`.
- `.dall.yml` files hold the same documents in YAML, but not types. Edit them with `dall apply` too; rewriting one drops its YAML comments.
- In `.dall` there are no comments, lists, or commas. To give several values, repeat the field line. Order is kept.
- UTF-8 without BOM. Indentation has no meaning; `dall fmt` sets it.
- IDs match `[A-Za-z0-9_.-]+`, are case-sensitive, and are unique in the whole project. They cannot start with `_` or end with `.`. Roles follow the same rules.
- Field keys match `[a-z][a-z0-9_]*`. Names starting with `_` belong to the tool.
- The first syntax error stops the load of the project.

## Values

| Form | Syntax | Rules |
|---|---|---|
| String | `"one line"` | Only `\"` and `\\` are escapes. |
| Bare | `approved`, `24`, `2026-12-18`, `true`, `app::req` | `[A-Za-z0-9_.+-]+`, with segments joined by `::`. |
| Reference | `@ID` or `@ID as role` | |
| Prose | ```` key: ``` ````, the lines, and a closing fence | The content is literal. The closing fence goes at column 0 and is at least as long as the opening one; use a longer fence if the content has its own. |

`@ID` inside a string or prose is a mention: it is checked, renamed, and shown by `refs` and `impact`, but it is not a typed reference. An `@` in `` `code` ``, in a fenced block, in a field with `format: code`, or in an address (`me@example.com`) is not a mention.

## Imports and type names

A type is named by its full name (`_std::docs::fr`, `app::req`) or by a name that a `use` of the same file gives it:

- `use _std::docs::fr` gives `fr`, and `use _std::docs::fr as req` gives `req`.
- `use _std::docs` gives the short name of every type directly in that namespace.

A file that names a `_std` type anywhere, even by its full name, needs a `use` that covers it. Types of the project do not need one. Imports never change the stored type or its hashes.

## Standard types

All of them are under `_std::docs::`.

| Area | Types |
|---|---|
| Requirements | `fr`, `nfr`, `ac` (acceptance criterion), `adr` (architecture decision), `scenario`, `testcase`, `evidence` |
| Contracts and law | `contract`, `event_contract`, `legal`, `obligation`, `source`, `term` |
| Processes | `process`, `activity`, `decision`, `flow`, `boundary`, `rule`, `kpi`, `risk`, `runbook` |
| Modeling | `diagram`, `actor`, `usecase`, `include`, `class`, `interface`, `component`, `association`, `dependency`, `generalization`, `realization`, `lifeline`, `message`, `state`, `transition`, `entity` |

`dall schema list` and `dall schema get` show only those that the project uses. To see the fields of another one, ask for it by its name: `dall schema get _std::docs::nfr`.

## Define a type

Type definitions can be written by hand, in any file without documents. They have no hashes and cannot contain `@` references. Run `dall check` after changing one: the documents that no longer follow it are `W-TYPE-STALE`, until you update them with `dall apply`. To rename, move or delete a type or a field use `dall schema apply`, which also changes its documents.

```text
_type <name> [+ <component> ...] {
  label: "Text"
  child: <type>
  _field <name> { ... }
  _type <local name> { ... }
  _check <name> { ... }
}
```

- `child` is repeatable and accepts `"*"`, with quotes, for any type. Without `child` or local types, the type has no children.
- A local type `X` inside `Y` is named `Y::X`, is a valid child of `Y`, and exists only inside it.
- **Composition** (`+ <component>`) takes the fields, children, and checks of the components. Fields and checks cannot be redeclared or collide.
  - A document of the composed type is accepted wherever a component is named: `target`, `child`, and the `child` and `from` of a check. A type that only has the same fields is not.
  - To extend a standard type, compose from it, so that the other standard types accept it.
  - A declared child replaces the inherited one that it is composed from. Declare both to accept both.
- Names are unique in the project, and `_std` is reserved.

Attributes of `_field`:

| Attribute | For | Meaning |
|---|---|---|
| `kind` | all, required | `string`, `prose`, `scalar`, `enum`, `date`, `number`, `bool`, `asset`, `external`, or `ref`. |
| `required` | all | `true` if no document can lack it at any stage. For what is needed from some stage on, use a check. |
| `many` | all | `true` to allow several values. |
| `values` | `enum`, required | One line for each value, as a bare token: `in_progress`, not `in progress`. |
| `format` | `prose` | How it is shown: `markdown` (default), `text`, or `code` (all of it is one block). |
| `target` | `ref` | Accepted type, repeatable, or `"*"`. Without it, any type. |
| `role` | `ref` | Accepted role, repeatable. If there is one, every reference must have a role. |
| `acyclic` | `ref` | `true` to reject cycles. |

An `asset` is a path from the root to a file that exists. An `external` is an address with a scheme, such as `https://`.

## Checks

A `_check` asks something of every document of its type.

| `strategy` | Its attributes | Met when |
|---|---|---|
| `field` | `field` | The field is not empty. |
| `child` | `child` (type or `"*"`) | There is a child of that type. |
| `incoming` | `from` (types, repeatable), `field` | Another document refers to it, from one of those types and in that field. |
| a `[tests.<name>]` | `optional` | It has a `_test` of that strategy. With `optional: true`, it may have one and nothing is asked. |

Attributes for all of them:

- `when_field` and `when_value` (repeatable): ask only the documents that have that field, or one of those values.
- `severity`: `error` (default) or `warning`.
- `message`: why it is asked. It is shown in the diagnostic.

An unmet check is `E-CHECK-FIELD`, `E-CHECK-CHILD`, `E-CHECK-INCOMING`, or `E-CHECK-TEST`, and `W-CHECK-*` if it is a warning.

## Configuration: `documentall.toml`

Only `name` is mandatory. A new project needs nothing else.

```toml
name = "my-docs"
format = "dall"            # of new documents: "dall" (default) or "yaml"
start = "home"             # ID of the document where reading begins
ack_limit = 30             # most nodes that one `dall review ack` accepts

[tests.unit]
kind = "code"
root = ".."                # from the project root; default "."
paths = ["src", "tests"]   # under that root, without ".."
unlinked = "error"         # tests without a document; default "warning"

[tests.lint]
kind = "command"
command = ["./lint.sh", "{target}"]
timeout = 60               # seconds
```

A strategy cannot be named `field`, `child`, or `incoming`. All of them accept `root`.

| `kind` | Keys | Target of `_test` | Checks that |
|---|---|---|---|
| `code` | `paths`, `unlinked` | `path::name` | The test exists. |
| `file` | | `path` | The file exists. |
| `url` | | `https://...` | The address is well formed. It never uses the network. |
| `command` | `command`, `timeout` | any text | The program exits with 0. It runs only with `dall check --run`, in `root` and without a shell. The target replaces `{target}`, or goes last. |
| `junit` | `paths` (`*.xml`) | `classname::name`, or `*` for all | The last run passed. A skipped test gives no result. |
| `lcov` | `paths` (`*.info`), `min` (0-100) | file, folder, or `*` | Executed lines reach `min` percent. |

`code` finds the `#[test]` functions of `.rs` files, and the `test` and `it` calls with a literal title in `*.test.*` and `*.spec.*` files of JavaScript and TypeScript. The name of a script test includes its groups, `path::outer > inner > title`, and a repeated name gets `#2`.

## Reserved fields and hashes

| Field | Meaning |
|---|---|
| `_nid` | Permanent identity. `rename` and `move` keep it. |
| `_hash` (`h1_`, `hash` in JSON) | Hash of the type, the ID, and the fields, without references, `_test`, or children. |
| `_ack` | The `h2_` that somebody accepted. |
| `_flag` | `suspicious`, or absent. It changes no hash. |
| `_test` | Target of the evidence; repeatable. |

`h2_` (`subtree_hash`) is calculated, not stored. An `_ack` is stale when it is not the current `h2_`, which changes when any of these does:

- the node's `h1_`, also by a `rename`, but then `apply` keeps the `_ack` if it was in force;
- its children, or their order;
- its references: the target, the role, or the content of the target or its children;
- the nodes that its texts mention, including one that is created or deleted;
- the code of its `code` tests (not comments or layout) or the bytes of its `file` targets. Results of `command`, `junit`, and `lcov` do not count.

The effect goes up to all the ancestors, but only one step through references and mentions: if A refers to B and B to C, a change in C makes B stale, not A. Renaming a node makes stale that node, its ancestors, and those that mention it in a text, but not those that only refer to it.

A node needs an `_ack` when it has children, when another node refers to it, or when it is a root with a reference, a mention, or a `_test`.
