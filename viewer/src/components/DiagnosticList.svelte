<script lang="ts">
  import type { Diagnostic } from "../lib/model/types";
  import RefLink from "./RefLink.svelte";

  let { items, showNode = true }: { items: Diagnostic[]; showNode?: boolean } = $props();
</script>

<ul class="diagnostics">
  {#each items as item, index (index)}
    <li class={item.severity}>
      <code>{item.code}</code>
      {#if showNode && item.node}<RefLink id={item.node} />{/if}
      <span>{item.message}</span>
      {#if item.file}
        <span class="muted path">{item.file}{item.line ? `:${item.line}` : ""}</span>
      {/if}
    </li>
  {/each}
</ul>
