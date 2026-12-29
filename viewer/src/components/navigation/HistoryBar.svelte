<script lang="ts">
  // What was opened in any view, most recent first.
  import { History } from "@lucide/svelte";
  import { flip } from "svelte/animate";
  import type { Model } from "../../lib/app.svelte";
  import KindTag from "../ui/KindTag.svelte";
  import RefLink from "../ui/RefLink.svelte";

  let {
    model,
    history,
    current,
  }: {
    model: Model;
    history: readonly string[];
    current: string | undefined;
  } = $props();

  let list = $state<HTMLElement>();
  // The one just opened is at the start, wherever the list was scrolled to.
  const latest = $derived(history[0]);
  $effect(() => {
    void latest;
    list?.scrollTo({ left: 0 });
  });
</script>

{#if history.length > 0}
  <nav class="flex min-w-0 items-start gap-2" aria-label="History">
    <span class="inline-flex h-6.5 shrink-0 items-center text-muted" title="History" role="img" aria-label="History">
      <History size={15} aria-hidden="true" />
    </span>
    <ol class="flex min-w-0 flex-1 scrollbar-thin gap-1.5 overflow-x-auto pb-2" bind:this={list}>
      {#each history as id (id)}
        <li
          class="visit relative inline-flex shrink-0 items-center gap-1.5 rounded-md border border-line bg-surface px-2 py-0.5 aria-current:border-action"
          aria-current={id === current ? "true" : undefined}
          animate:flip={{ duration: 200 }}
        >
          <KindTag kind={model.world.elements.get(id)?.kind ?? ""} plain />
          <RefLink {id} />
        </li>
      {/each}
    </ol>
  </nav>
{/if}
