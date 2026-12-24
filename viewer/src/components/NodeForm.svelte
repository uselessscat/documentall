<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import type { Draft } from "../lib/editing/draft";
  import type { TypeDef } from "../lib/model/types";
  import FieldInput from "./FieldInput.svelte";

  let {
    model,
    type,
    draft = $bindable(),
    conflicts = {},
    onresolve,
  }: {
    model: Model;
    type: TypeDef;
    draft: Draft;
    /** Fields that also changed on disk, with the values there. */
    conflicts?: Draft;
    onresolve?: (field: string, keep: "mine" | "theirs") => void;
  } = $props();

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
    <FieldInput
      {model}
      {name}
      {def}
      bind:values={() => draft[name] ?? [], (next) => (draft[name] = next)}
      theirs={conflicts[name]}
      onresolve={(keep) => onresolve?.(name, keep)}
    />
  {/if}
{/each}
