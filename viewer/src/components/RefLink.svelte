<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { nodeHref } from "../lib/router";

  let { id, label }: { id: string; label?: string | undefined } = $props();

  const known = $derived(app.model?.byId.has(id) ?? false);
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

{#if known}
  <a
    class={["ref", { titled: label !== undefined }]}
    href={nodeHref(id)}
    onmouseenter={show}
    onmouseleave={hide}
    onfocus={show}
    onblur={hide}
    onclick={(event) => {
      if (event.shiftKey) {
        event.preventDefault();
        app.openBeside(id);
      }
    }}>{label ?? id}</a
  >
{:else}
  <span class="ref broken">{label ?? id}</span>
{/if}
