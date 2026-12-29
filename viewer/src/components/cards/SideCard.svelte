<script lang="ts">
  // The card of an element at the side of a table, with its reader over it.
  import type { Snippet } from "svelte";
  import { app, type Model } from "../../lib/app.svelte";
  import { readField } from "../../lib/model/nodes";
  import type { Element } from "../../lib/model/world";
  import NodeCard from "./NodeCard.svelte";
  import Reader from "./Reader.svelte";
  import StructureCard from "./StructureCard.svelte";

  let { model, element, controls }: { model: Model; element: Element; controls: Snippet } = $props();

  const node = $derived(model.byId.get(element.id));
  const reading = $derived(readField(model, app.reading));
</script>

<div class="h-full" inert={reading !== null}>
  {#key element.id}
    {#if node}
      <NodeCard {model} {node} {controls} />
    {:else}
      <StructureCard {model} {element} {controls} />
    {/if}
  {/key}
</div>
{#if reading}<Reader {...reading} onclose={() => (app.reading = null)} />{/if}
