<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel, presentKinds, summary } from "../lib/bundle";
  import { edgesBetween, edgeType } from "../lib/graph";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();

  const MAX_ROWS = 200;
  const MAX_COLUMNS = 60;

  const kinds = $derived(presentKinds(model));
  // Default to the most connected pair of different types.
  const fallback = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const relation of model.relations) {
      const from = model.byId.get(relation.from)?.kind ?? "";
      if (from === relation.target_kind) continue;
      const key = `${from} ${relation.target_kind}`;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    const best = [...counts].sort((a, b) => b[1] - a[1])[0]?.[0].split(" ");
    return { rows: best?.[0] ?? kinds[0] ?? "", columns: best?.[1] ?? kinds[1] ?? kinds[0] ?? "" };
  });
  const rowKind = $derived(app.route.params.get("rows") ?? fallback.rows);
  const columnKind = $derived(app.route.params.get("columns") ?? fallback.columns);
  const rows = $derived(model.nodes.filter((node) => node.kind === rowKind));
  const allColumns = $derived(model.nodes.filter((node) => node.kind === columnKind));
  const columns = $derived(allColumns.slice(0, MAX_COLUMNS));

  function cell(row: string, column: string): string {
    const names = edgesBetween(model.graph, row, column).map((edge) =>
      edgeType(model.graph.getEdgeAttributes(edge)).replaceAll("_", " "),
    );
    return [...new Set(names)].join(", ");
  }
  const linked = $derived(
    rows.filter((row) =>
      model.graph.neighbors(row.id).some((other) => model.byId.get(other)?.kind === columnKind),
    ).length,
  );
</script>

<h1>Matrix</h1>
<div class="filters">
  <label>
    Rows
    <select value={rowKind} onchange={(event) => app.setParams({ rows: event.currentTarget.value })}>
      {#each kinds as kind (kind)}<option value={kind}>{kindLabel(model.profile, kind)}</option>{/each}
    </select>
  </label>
  <label>
    Columns
    <select value={columnKind} onchange={(event) => app.setParams({ columns: event.currentTarget.value })}>
      {#each kinds as kind (kind)}<option value={kind}>{kindLabel(model.profile, kind)}</option>{/each}
    </select>
  </label>
  <span class="muted" role="status">
    {linked} of {rows.length} rows have a direct relation{rows.length > MAX_ROWS || allColumns.length > MAX_COLUMNS
      ? `. Showing the first ${Math.min(rows.length, MAX_ROWS)} rows and ${columns.length} columns`
      : ""}
  </span>
</div>
<div class="table-scroll">
  <table class="matrix">
    <thead>
      <tr>
        <th></th>
        {#each columns as column (column.id)}<th scope="col" title={summary(column)}><RefLink id={column.id} /></th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each rows.slice(0, MAX_ROWS) as row (row.id)}
        <tr>
          <th scope="row" title={summary(row)}><RefLink id={row.id} /></th>
          {#each columns as column (column.id)}
            {const text = $derived(cell(row.id, column.id))}
            <td class={{ linked: text !== "" }}>{text}</td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>
