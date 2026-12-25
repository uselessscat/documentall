<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { findStructures } from "../lib/model/world";
  import { nodeHref, viewHref } from "../lib/navigation/router";
  import { NAVIGATION } from "../lib/navigation/menu";
  import type { Match } from "../lib/search/search";
  import KindTag from "./KindTag.svelte";

  let { model }: { model: Model } = $props();

  /** Why something that does not have what was typed is in the list. */
  const DETAIL: Record<Match, string> = { exact: "", fuzzy: "Similar", related: "Related" };

  let dialog: HTMLDialogElement;
  let query = $state("");
  let active = $state(0);
  $effect(() => dialog.showModal());

  interface Item {
    key: string;
    href: string;
    title: string;
    detail: string;
    kind?: string;
  }

  const items = $derived.by((): Item[] => {
    const text = query.trim().toLowerCase();
    const itemOf = (id: string, match?: Match): Item[] => {
      const element = model.world.elements.get(id);
      if (!element) return [];
      const { name, detail, kind, layer } = element;
      // The symbol next to it already says the type of a node.
      return [{ key: `n:${id}`, href: nodeHref(id), title: name, detail: layer === "nodes" ? DETAIL[match ?? "exact"] : detail, kind }];
    };
    const views = NAVIGATION.filter(({ label }) => label.toLowerCase().includes(text)).map(
      ({ view, label }): Item => ({ key: `v:${view}`, href: viewHref(view), title: label, detail: "View" }),
    );
    if (!text) return [...app.recent.flatMap((id) => itemOf(id)), ...views];
    const found = model.search(query).slice(0, 30);
    const nodes = (wanted: (match: Match) => boolean) =>
      found.filter(({ match }) => wanted(match)).flatMap(({ node, match }) => itemOf(node.id, match));
    return [
      ...findStructures(model.world, text).slice(0, 5).flatMap(({ id }) => itemOf(id)),
      ...nodes((match) => match === "exact"),
      // Its name has what was typed; what follows only resembles it.
      ...views,
      ...nodes((match) => match !== "exact"),
    ];
  });

  function go(item: Item | undefined) {
    if (!item) return;
    app.paletteOpen = false;
    location.hash = item.href;
  }
  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      active = Math.max(0, Math.min(items.length - 1, active + step));
      document.getElementById(`palette-${active}`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      event.preventDefault();
      go(items[active]);
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="palette"
  aria-label="Go to node or view"
  onclose={() => (app.paletteOpen = false)}
  onclick={(event) => {
    if (event.target === dialog) dialog.close();
  }}
>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    autofocus
    role="combobox"
    aria-label="Go to"
    aria-expanded="true"
    aria-controls="palette-list"
    aria-activedescendant={items[active] ? `palette-${active}` : undefined}
    placeholder="ID or text"
    bind:value={query}
    oninput={() => (active = 0)}
    {onkeydown}
  />
  <ul id="palette-list" role="listbox" aria-label="Results">
    {#each items as item, index (item.key)}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li id={`palette-${index}`} role="option" aria-selected={index === active} onclick={() => go(item)}>
        <strong>{item.title}</strong>
        {#if item.kind}<KindTag kind={item.kind} />{/if}
        <span class="muted clip">{item.detail}</span>
      </li>
    {:else}
      <li class="muted">Nothing matches “{query}”.</li>
    {/each}
  </ul>
</dialog>
