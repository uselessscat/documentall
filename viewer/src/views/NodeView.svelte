<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import LocalGraph from "../components/LocalGraph.svelte";
  import NodeCard from "../components/NodeCard.svelte";

  let { model, id }: { model: Model; id: string } = $props();

  const node = $derived(model.byId.get(id));
  const side = $derived(app.side.flatMap((other) => model.byId.get(other) ?? []));
</script>

{#if node}
  <div class="node-view">
    <NodeCard {model} {node} />
    <aside aria-label="Related">
      <LocalGraph {model} {id} />
      {#each side as other (other.id)}<NodeCard {model} node={other} aside />{/each}
    </aside>
  </div>
{:else}
  <div class="empty">
    <h1>{id} is not in this model</h1>
    <p>It may have been renamed or removed. <button onclick={() => (app.paletteOpen = true)}>Search</button></p>
  </div>
{/if}
