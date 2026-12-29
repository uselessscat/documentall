<script lang="ts">
  import type { Diagnostic } from "../../lib/model/types";
  import RefLink from "./RefLink.svelte";

  let { items, showNode = true }: { items: Diagnostic[]; showNode?: boolean } = $props();
</script>

<ul>
  {#each items as item, index (index)}
    <li class="flex flex-wrap gap-x-2.5 gap-y-1 border-b border-line py-1.5 wrap-anywhere">
      <code class={{ "text-error": item.severity === "error", "text-warning": item.severity === "warning" }}>
        {item.code}
      </code>
      {#if showNode && item.node}<RefLink id={item.node} />{/if}
      <span>{item.message}</span>
      {#if item.file}
        <span class="path text-muted">{item.file}{item.line ? `:${item.line}` : ""}</span>
      {/if}
    </li>
  {/each}
</ul>
