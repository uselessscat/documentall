<script lang="ts">
  // Elements linked in one way, by the name that identifies them.
  import RefLink from "./RefLink.svelte";

  let { label, hint = "", ids }: { label: string; hint?: string; ids: Iterable<string> } = $props();
  const all = $derived([...ids]);
</script>

{#if all.length > 0}
  <div class="relation-group">
    <h4>{label.replaceAll("_", " ")} {#if hint}<span class="muted">{hint}</span>{/if}</h4>
    <ul class="ids">{#each all as id, index (index)}<li><RefLink {id} /></li>{/each}</ul>
  </div>
{/if}
