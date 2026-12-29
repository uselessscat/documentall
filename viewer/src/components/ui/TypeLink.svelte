<script lang="ts">
  // A type by its label. A standard type that no document uses has no card to open.
  import type { Model } from "../../lib/app.svelte";
  import { typeId } from "../../lib/model/ids";
  import { kindLabel } from "../../lib/model/kinds";
  import RefLink from "./RefLink.svelte";

  let { model, kind }: { model: Model; kind: string } = $props();

  const label = $derived(kindLabel(model.profile, kind));
</script>

{#if kind === "*"}
  any type
{:else if model.world.elements.has(typeId(kind))}
  <RefLink id={typeId(kind)} {label} />
{:else}
  <span title={kind}>{label}</span>
{/if}
