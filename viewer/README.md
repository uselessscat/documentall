# documentall viewer

The local viewer and editor that `dall view` serves and `dall export --html` copies into a static folder. Svelte, TypeScript and Vite.

## Development

The build in `dist` (`index.html`, `app.js`, `app.css`) is committed and embedded in the `dall` binary, and CI checks that it matches the source. After changing the viewer, from this directory:

```bash
npm ci
npm run check && npm test && npm run build
cargo build && npx playwright install chromium-headless-shell && npm run e2e
```

`npm run coverage` runs the unit tests and measures `src/lib`, and `npm run e2e:report` runs the browser tests. Only these two write reports in `target/reports`, where `dall --root docs check` reads them: run them without filters.

## Architecture

| Path | Holds |
|---|---|
| `src/views` | One component per screen |
| `src/components` | Flat, and only draws |
| `src/lib` | Rules and state, tested without a browser |

`src/lib` has one folder per capability around a pure core, and dependencies only point towards it:

| Folder | Holds | May import |
|---|---|---|
| `model` | What an export says: records, indexes, graph, traces | nothing |
| `canvas` | Geometry and automatic placement | nothing |
| `navigation` | Addresses, the current route and the menu | nothing |
| `presentation` | Colors, prose formats (`formats/`: one strategy per `format:` of the profile, in a registry), Markdown and how cards group their content | `model` |
| `search` | Full-text index and filters | `model` |
| `exploration` | What is open in a workspace, its boxes and graph | `model`, `canvas` |
| `session` | The published model, its updates and where it comes from; declares the `ReadModel` port | `model`, `search`, `presentation` |
| `editing` | Drafts, operations and proposals; declares the `ChangeWriter` port | `model`, `session` |
| `server` | Adapters: the `dall view` API and what it leaves in the page | `model`, `session`, `editing` |

`src/lib/app.svelte.ts` is the composition root and the only file that may import them all: it coordinates the features, and each one keeps its own state.

`tests/unit/architecture.test.ts` enforces the second table and rejects import cycles. A new folder in `src/lib` needs its rule there and its row here.

## Tests

- `tests/unit` mirrors `src/lib`: the tests of `lib/search/filters.ts` are in `unit/search/filters.test.ts`. Next to them, `architecture.test.ts` and `performance.test.ts` are about the whole.
- `tests/e2e` drives the real `dall` binary, with one file per area of the interface.
- Each has a `support` folder with its fixtures and helpers. The unit fixtures are the golden exports of the Rust suite, so both sides test one contract.
