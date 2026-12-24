<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { neighborhood } from "../lib/graph";
  import { nodeHref } from "../lib/router";
  import EdgeDetail from "./EdgeDetail.svelte";
  import GraphCanvas from "./GraphCanvas.svelte";

  let { model, id }: { model: Model; id: string } = $props();

  let hops = $state(1);
  let edge = $state<string | null>(null);
  const selection = $derived(neighborhood(model.graph, id, hops, { nodes: 120, edges: 400 }));
  $effect(() => {
    void id;
    edge = null;
  });
</script>

<section class="panel" data-testid="local-graph">
  <header class="row spread">
    <h3>Local graph</h3>
    <div class="segmented" role="group" aria-label="Distance">
      {#each [1, 2] as value (value)}
        <button aria-pressed={hops === value} onclick={() => (hops = value)}>
          {value} {value === 1 ? "hop" : "hops"}
        </button>
      {/each}
    </div>
  </header>
  <GraphCanvas
    {model}
    {selection}
    focus={id}
    label={`Relations within ${hops} hops of ${id}`}
    onnode={(node) => (location.hash = nodeHref(node))}
    onedge={(key) => (edge = key)}
  />
  <p class="muted small">
    Solid: contains. Dashed: reference.{selection.truncated ? " Only the nearest nodes are shown." : ""}
  </p>
  {#if edge}<EdgeDetail {model} {edge} onclose={() => (edge = null)} />{/if}
</section>
