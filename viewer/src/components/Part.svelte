<script lang="ts">
  // A section of a card. Folded, it still says the essential next to its name.
  import type { Snippet } from "svelte";

  let {
    title,
    open = false,
    brief,
    children,
  }: { title: string; open?: boolean; brief?: Snippet; children: Snippet } = $props();
</script>

<details aria-label={title} {open}>
  <summary class="cursor-pointer">
    <h3 class="inline">{title}</h3>
    {#if brief}<span class="ml-2 inline-flex flex-wrap gap-1 align-middle">{@render brief()}</span>{/if}
  </summary>
  <div class="mt-2.5 flex flex-col gap-3">{@render children()}</div>
</details>
