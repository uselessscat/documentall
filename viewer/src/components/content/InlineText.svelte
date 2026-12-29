<script lang="ts">
  import type { Inline } from "../../lib/presentation/formats/format";
  import InlineText from "./InlineText.svelte";
  import RefLink from "../ui/RefLink.svelte";

  let { inline }: { inline: Inline[] } = $props();
</script>

{#each inline as part, index (index)}{#if part.type === "text"}{part.text}{:else if part.type === "code"}<code>
      {part.text}
    </code>{:else if part.type === "link"}<a href={part.href} target="_blank" rel="noreferrer">
      <InlineText inline={part.inline} />
    </a>{:else if part.type === "image"}<img
      class="block max-h-96 max-w-full"
      src={part.src}
      alt={part.alt}
    />{:else if part.type === "mention"}<RefLink
      id={part.id}
      label={`@${part.id}`}
    />{:else if "inline" in part}<svelte:element this={part.type}>
      <InlineText inline={part.inline} />
    </svelte:element>{/if}{/each}
