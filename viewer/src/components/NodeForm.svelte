<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import type { Draft } from "../lib/edit";
  import type { TypeDef } from "../lib/types";
  import FieldInput from "./FieldInput.svelte";

  let { model, type, draft = $bindable() }: { model: Model; type: TypeDef; draft: Draft } = $props();

  // Required fields first, then the profile order.
  const names = $derived(
    Object.keys(type.fields).sort(
      (a, b) => Number(type.fields[b]?.required) - Number(type.fields[a]?.required),
    ),
  );
</script>

{#each names as name (name)}
  {const def = $derived(type.fields[name])}
  {#if def}
    <FieldInput {model} {name} {def} bind:values={() => draft[name] ?? [], (next) => (draft[name] = next)} />
  {/if}
{/each}
