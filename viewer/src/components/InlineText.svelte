<script lang="ts">
  import type { Inline } from "../lib/presentation/prose";
  import RefLink from "./RefLink.svelte";

  let { inline }: { inline: Inline[] } = $props();
</script>

{#each inline as part, index (index)}{#if part.type === "text"}{part.text}{:else if part.type === "code"}<code
      >{part.text}</code
    >{:else if part.type === "strong"}<strong>{part.text}</strong>{:else if part.type === "link"}<a
      href={part.href}
      target="_blank"
      rel="noreferrer">{part.href}</a
    >{:else if part.type === "mention"}<RefLink id={part.id} label={`@${part.id}`} />{/if}{/each}
