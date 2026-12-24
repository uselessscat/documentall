<script lang="ts">
  import { getContext } from "svelte";
  import { app } from "../lib/app.svelte";

  let { id, label }: { id: string; label?: string | undefined } = $props();

  /** ID of the card this link is in, when it is in one. */
  const card = getContext<(() => string) | undefined>("card");
  const element = $derived(app.model?.world.elements.get(id));
  let timer: ReturnType<typeof setTimeout> | undefined;

  function show(event: Event) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    clearTimeout(timer);
    timer = setTimeout(() => (app.hover = { id, rect }), 250);
  }
  function hide() {
    clearTimeout(timer);
    app.hover = null;
  }
  $effect(() => () => clearTimeout(timer));
</script>

{#if element}
  <a
    class={["ref", { titled: label !== undefined }]}
    href={app.href(id)}
    onmouseenter={show}
    onmouseleave={hide}
    onfocus={show}
    onblur={hide}
    onclick={(event) => {
      if (!event.ctrlKey && !event.metaKey && !event.shiftKey) app.follow(id, card?.() ?? null);
    }}>{label ?? element.name}</a
  >
{:else}
  <span class="ref broken">{label ?? id}</span>
{/if}
