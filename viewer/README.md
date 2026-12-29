# documentall viewer

The local viewer and editor that `dall view` serves and `dall export --html` copies into a static folder. Svelte, TypeScript and Vite.

## Development

The `dall` binary embeds the build in `dist` (`index.html`, `app.js`, `app.css`), which Git ignores and `cargo build` needs. After changing the viewer:

```bash
just setup
just lint-viewer test-viewer test-browser
```

The recipes build the viewer when its source is newer. `just test-viewer` also measures the coverage of `src/lib`. The two of `test` write reports in `target/reports`, where `just docs` reads them; to run a part of a suite, use `npm test` or `npm run e2e`, which do not.

## UI

Use Bits UI for dialogs, command navigation, the options of the filters, reference suggestions and tooltips. Documentall supplies the search results and their order. Use unprefixed Tailwind utilities and the shared theme in `src/app.css`. The canvas of the boxes and rendered documents use their own layout rules, so the build omits Tailwind Preflight.

Svelte Flow draws the boxes, which are elements, and Sigma draws the graph with WebGL, whose look is in `src/components/canvas/graph-style.ts`. Its styles are declared without functions: with one, Sigma looks at every node again whenever something moves. The forces of the graph (`src/lib/canvas`) run in a worker inlined in `app.js`, because an export opened from `file://` cannot load another file.

`npm run lint` checks Tailwind utilities and canonical class names with ESLint; `npm run lint:fix` rewrites canonical class names. `npm run format` formats the viewer with Prettier and sorts Tailwind classes in the same order as the Tailwind CLI (`just format-viewer`). Both read the theme from `src/app.css`, and the viewer's own classes are whitelisted in `eslint.config.js`.

When upgrading Bits UI, run the browser tests of the palette and the filters. The Vite plugin in `vite.config.ts` replaces the inline display style on the command item wrapper with the Tailwind `contents` class to preserve the content security policy of both viewer builds.

## Architecture

| Path             | Holds                                       |
| ---------------- | ------------------------------------------- |
| `src/views`      | One component per screen                    |
| `src/components` | What the screens are made of; it only draws |
| `src/lib`        | Rules and state, tested without a browser   |

`src/components` has `Workspace.svelte`, which puts Explore and Traceability together, and one folder per role:

| Folder       | Holds                                                                                       |
| ------------ | ------------------------------------------------------------------------------------------- |
| `canvas`     | The graph and the boxes, how they are moved and drawn, the legend and the detail of an edge |
| `cards`      | Cards to read a node or a type, and their parts                                             |
| `content`    | Rich text                                                                                   |
| `ui`         | Small pieces and links that everything shares                                               |
| `checks`     | Results of the checks                                                                       |
| `editing`    | Forms, and how a change is proposed and written                                             |
| `filters`    | Filters and layers                                                                          |
| `navigation` | The palette and the history                                                                 |

`src/lib` has one folder per capability around a pure core, and dependencies only point towards it:

| Folder         | Holds                                                                                                                                                           | May import                        |
| -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `model`        | What an export says: records, indexes, graph, traces                                                                                                            | nothing                           |
| `canvas`       | Geometry and automatic placement                                                                                                                                | nothing                           |
| `navigation`   | Addresses, the current route and the menu                                                                                                                       | nothing                           |
| `presentation` | Colors, prose formats (`formats/`: one strategy per `format:` of the profile, in a registry), Markdown, how cards group their content and the rows of the table | `model`                           |
| `search`       | Full-text index and filters                                                                                                                                     | `model`                           |
| `exploration`  | What is open in a workspace, its boxes and graph, and how the table is arranged                                                                                 | `model`, `canvas`                 |
| `session`      | The published model, its updates and where it comes from; declares the `ReadModel` port                                                                         | `model`, `search`, `presentation` |
| `editing`      | Drafts, operations and proposals; declares the `ChangeWriter` port                                                                                              | `model`, `session`                |
| `server`       | Adapters: the `dall view` API and what it leaves in the page                                                                                                    | `model`, `session`, `editing`     |

`src/lib/app.svelte.ts` is the composition root and the only file that may import them all: it coordinates the features, and each one keeps its own state.

`tests/unit/architecture.test.ts` enforces the second table and rejects import cycles. A new folder in `src/lib` needs its rule there and its row here.

## Tests

- `tests/unit` mirrors `src/lib`: the tests of `lib/search/filters.ts` are in `unit/search/filters.test.ts`. Next to them, `architecture.test.ts` and `performance.test.ts` are about the whole.
- `tests/e2e` drives the real `dall` binary, with one file per area of the interface.
- Each has a `support` folder with its fixtures and helpers. The unit fixtures are the golden exports of the Rust suite, so both sides test one contract.
