<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { edgesBetween } from "../lib/model/graph";
  import RefLink from "./RefLink.svelte";

  let { model, edge, onclose }: { model: Model; edge: string; onclose: () => void } = $props();

  const STRUCTURE = {
    contains: "contains (containment)",
    instance: "instance (of a type)",
    defines: "defines (in a file)",
  };

  // Parallel relations overlap on screen, so describe the whole pair.
  const edges = $derived.by(() => {
    if (!model.world.graph.hasEdge(edge)) return [];
    const [source, target] = model.world.graph.extremities(edge);
    const others = edgesBetween(model.world.graph, source, target).filter((key) => key !== edge);
    return [edge, ...others].map((key) => ({
      key,
      attributes: model.world.graph.getEdgeAttributes(key),
      source: model.world.graph.source(key),
      target: model.world.graph.target(key),
    }));
  });
</script>

{#if edges.length > 0}
  <div class="edge-detail" data-testid="edge-detail">
    <button class="icon close" aria-label="Close relation detail" onclick={onclose}>×</button>
    {#each edges as { key, attributes, source, target } (key)}
      <dl>
        <dt>From</dt>
        <dd><RefLink id={source} /></dd>
        <dt>{attributes.type === "contains" ? "Relation" : "Field"}</dt>
        <dd>{attributes.type === "contains" ? STRUCTURE[attributes.field] : attributes.field}</dd>
        {#if attributes.role}
          <dt>Role</dt>
          <dd>{attributes.role}</dd>
        {/if}
        <dt>To</dt>
        <dd><RefLink id={target} /></dd>
        <dt>Inverse</dt>
        <dd>{attributes.inverse ?? "not named by the profile"}</dd>
      </dl>
    {/each}
  </div>
{/if}
