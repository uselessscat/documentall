<script lang="ts">
  // A section of a card. Folded, it still says the essential next to its name.
  import type { Snippet } from "svelte";

  let { title, open = false, brief, children }: { title: string; open?: boolean; brief?: Snippet; children: Snippet } =
    $props();
</script>

<details class="part" aria-label={title} {open}>
  <summary><h3>{title}</h3>{#if brief}<span class="brief">{@render brief()}</span>{/if}</summary>
  <div class="content">{@render children()}</div>
</details>
