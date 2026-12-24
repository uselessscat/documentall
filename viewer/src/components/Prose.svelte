<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { parseProse } from "../lib/presentation/prose";
  import InlineText from "./InlineText.svelte";

  let { text }: { text: string } = $props();
  const blocks = $derived(parseProse(text, (id) => app.model?.byId.has(id) ?? false));
</script>

<div class="prose">
  {#each blocks as block, index (index)}
    {#if block.type === "code"}
      <pre>{block.text}</pre>
    {:else if block.type === "list"}
      <svelte:element this={block.ordered ? "ol" : "ul"}>
        {#each block.items as item, position (position)}
          <li><InlineText inline={item} /></li>
        {/each}
      </svelte:element>
    {:else if block.type === "heading"}
      <p class="heading"><InlineText inline={block.inline} /></p>
    {:else}
      <p><InlineText inline={block.inline} /></p>
    {/if}
  {/each}
</div>
