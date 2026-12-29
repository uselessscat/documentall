<script lang="ts">
  import { X } from "@lucide/svelte";
  import type { Model } from "../../lib/app.svelte";
  import { edgesBetween } from "../../lib/model/graph";
  import RefLink from "../ui/RefLink.svelte";

  let { model, edge, onclose }: { model: Model; edge: string; onclose: () => void } = $props();

  const STRUCTURE = {
    contains: "contains (containment)",
    instance: "instance (of a type)",
    defines: "defines (in a file)",
    composes: "composes (type component)",
    child: "child (allowed by schema)",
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
  <div
    class="absolute top-2.5 right-2.5 z-6 flex max-h-[70%] max-w-[min(24rem,90%)] flex-col gap-2.5 overflow-auto rounded-md bg-raised px-3.5 py-3"
    data-testid="edge-detail"
  >
    <button class="icon absolute top-1 right-1" aria-label="Close relation detail" onclick={onclose}>
      <X size={14} aria-hidden="true" />
    </button>
    {#each edges as { key, attributes, source, target } (key)}
      <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-0.5">
        <dt class="text-muted">From</dt>
        <dd class="wrap-anywhere"><RefLink id={source} /></dd>
        {#if attributes.type === "ref"}
          <dt class="text-muted">Field</dt>
          <dd class="wrap-anywhere">{attributes.field}</dd>
        {:else if attributes.type === "mention"}
          <dt class="text-muted">Relation</dt>
          <dd class="wrap-anywhere">mention</dd>
          <dt class="text-muted">Field</dt>
          <dd class="wrap-anywhere">{attributes.field}</dd>
        {:else}
          <dt class="text-muted">Relation</dt>
          <dd class="wrap-anywhere">{STRUCTURE[attributes.field]}</dd>
        {/if}
        {#if attributes.role}
          <dt class="text-muted">Role</dt>
          <dd class="wrap-anywhere">{attributes.role}</dd>
        {/if}
        <dt class="text-muted">To</dt>
        <dd class="wrap-anywhere"><RefLink id={target} /></dd>
      </dl>
    {/each}
  </div>
{/if}
