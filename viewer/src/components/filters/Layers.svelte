<script lang="ts">
  import { LAYERS, type Layer } from "../../lib/model/ids";

  let { layers = $bindable() }: { layers: ReadonlySet<Layer> } = $props();

  const LABELS: Record<Layer, string> = { types: "Types", nodes: "Nodes", folders: "Folders" };

  function toggle(layer: Layer) {
    const next = new Set(layers);
    if (!next.delete(layer)) next.add(layer);
    // Something has to be shown.
    if (next.size > 0) layers = next;
  }
</script>

<div class="inline-flex" role="group" aria-label="Show">
  {#each LAYERS as layer (layer)}
    <button
      class="-ml-px rounded-none first:ml-0 first:rounded-l-md last:rounded-r-md aria-pressed:relative aria-pressed:bg-raised"
      aria-pressed={layers.has(layer)}
      onclick={() => toggle(layer)}
    >
      {LABELS[layer]}
    </button>
  {/each}
</div>
