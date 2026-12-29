<script lang="ts">
  // What holds an element, outermost first, and the file where it is.
  import { ChevronRight } from "@lucide/svelte";
  import { pathId } from "../../lib/model/ids";
  import RefLink from "./RefLink.svelte";

  let { path, file = "" }: { path: readonly string[]; file?: string } = $props();
</script>

<nav class="flex flex-wrap items-center gap-1 text-sm" aria-label="Containment">
  {#if file}<span class="path"><RefLink id={pathId(file)} label={file} /></span>{/if}
  {#each path as id, index (id)}
    {#if index > 0 || file}<ChevronRight size={12} aria-hidden="true" />{/if}
    <RefLink {id} />
  {/each}
</nav>
