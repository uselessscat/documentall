<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { applyFilters, filtersFromParams } from "../lib/filters";
  import { selectGraph } from "../lib/graph";
  import { nodeHref } from "../lib/router";
  import Badges from "../components/Badges.svelte";
  import EdgeDetail from "../components/EdgeDetail.svelte";
  import FilterBar from "../components/FilterBar.svelte";
  import GraphCanvas from "../components/GraphCanvas.svelte";
  import KindTag from "../components/KindTag.svelte";
  import { summary } from "../lib/bundle";

  let { model }: { model: Model } = $props();

  const CAPS = { nodes: 400, edges: 1200 };
  /** Models up to this size are readable without narrowing them first. */
  const SMALL = 150;

  let selected = $state<string | null>(null);
  let edge = $state<string | null>(null);

  const filters = $derived(filtersFromParams(app.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const edgeTypes = $derived(app.route.params.getAll("edge"));
  // Asking for some relations means asking for the nodes they connect.
  const minDegree = $derived(
    Math.max(0, Number(app.route.params.get("min") ?? (edgeTypes.length > 0 ? 1 : 0)) || 0),
  );
  const narrowed = $derived(
    filters.q !== "" || Object.keys(filters.values).length > 0 || edgeTypes.length > 0 || minDegree > 0,
  );
  const show = $derived(narrowed || model.nodes.length <= SMALL);
  const selection = $derived(
    selectGraph(model.graph, show ? matches.map((node) => node.id) : [], {
      edgeTypes: edgeTypes.length > 0 ? new Set(edgeTypes) : null,
      minDegree,
      caps: CAPS,
    }),
  );
  const node = $derived(selected ? model.byId.get(selected) : undefined);

  function toggleEdge(type: string) {
    const next = edgeTypes.includes(type) ? edgeTypes.filter((item) => item !== type) : [...edgeTypes, type];
    app.setParams({ edge: next });
  }
</script>

<h1>Graph</h1>
<FilterBar {model} count={matches.length} />
<div class="filters">
  <details class="facet">
    <summary class={{ active: edgeTypes.length > 0 }}>
      Relations{edgeTypes.length > 0 ? ` (${edgeTypes.length})` : ""}
    </summary>
    <div class="facet-options">
      {#each model.edgeTypes as type (type)}
        <label>
          <input type="checkbox" checked={edgeTypes.includes(type)} onchange={() => toggleEdge(type)} />
          {type.replaceAll("_", " ")}
        </label>
      {/each}
    </div>
  </details>
  <label>
    Minimum degree
    <input
      type="number"
      min="0"
      max="99"
      value={minDegree}
      oninput={(event) => app.setParams({ min: event.currentTarget.value })}
    />
  </label>
  {#if selection.truncated}
    <span class="chip warn">Showing the {selection.nodes.length} best connected nodes</span>
  {/if}
</div>

{#if !show}
  <p class="empty">
    This model has {model.nodes.length} nodes. Choose a type, a relation or a search term to draw a part of it.
  </p>
{:else if selection.nodes.length === 0}
  <p class="empty">No node matches these filters.</p>
{:else}
  <div class="graph-view">
    <GraphCanvas
      {model}
      {selection}
      focus={selected}
      label="Filtered graph"
      onnode={(id) => {
        selected = id;
        edge = null;
      }}
      onedge={(key) => {
        edge = key;
        selected = null;
      }}
    />
    <aside aria-label="Selection">
      {#if node}
        <div class="card" data-testid="graph-selection">
          <div class="row"><KindTag kind={node.kind} /> <strong class="id">{node.id}</strong></div>
          <p>{summary(node)}</p>
          <div class="row"><Badges {node} compact /></div>
          <a href={nodeHref(node.id)}>Open card</a>
        </div>
      {:else if edge}
        <EdgeDetail {model} {edge} onclose={() => (edge = null)} />
      {:else}
        <p class="muted">Select a node or a relation to read it here.</p>
      {/if}
      <h3>Types shown</h3>
      <ul class="legend">
        {#each [...new Set(selection.nodes.map((id) => model.byId.get(id)?.kind ?? ""))].sort() as kind (kind)}
          <li><KindTag {kind} /></li>
        {/each}
      </ul>
      <p class="muted small">Solid: contains. Dashed: reference.</p>
    </aside>
  </div>
{/if}
