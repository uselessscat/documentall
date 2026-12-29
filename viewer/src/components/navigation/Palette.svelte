<script lang="ts">
  import { Command, Dialog } from "bits-ui";
  import { app, type Model } from "../../lib/app.svelte";
  import { findStructures } from "../../lib/model/world";
  import { nodeHref } from "../../lib/navigation/router";
  import { NAVIGATION } from "../../lib/navigation/menu";
  import type { Match } from "../../lib/search/search";
  import KindTag from "../ui/KindTag.svelte";

  let { model }: { model: Model } = $props();

  /** Why something that does not have what was typed is in the list. */
  const DETAIL: Record<Match, string> = { exact: "", fuzzy: "Similar", related: "Related" };

  let query = $state("");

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
      return [
        {
          key: `n:${id}`,
          href: nodeHref(id),
          title: name,
          detail: layer === "nodes" ? DETAIL[match ?? "exact"] : detail,
          kind,
        },
      ];
    };
    const views = NAVIGATION.filter(({ label }) => label.toLowerCase().includes(text)).map(({ view, label }): Item => ({
      key: `v:${view}`,
      href: app.viewLink(view),
      title: label,
      detail: "View",
    }));
    if (!text) return [...app.recent.flatMap((id) => itemOf(id)), ...views];
    const found = model.search(query).slice(0, 30);
    const nodes = (wanted: (match: Match) => boolean) =>
      found.filter(({ match }) => wanted(match)).flatMap(({ node, match }) => itemOf(node.id, match));
    return [
      ...findStructures(model.world, text)
        .slice(0, 5)
        .flatMap(({ id }) => itemOf(id)),
      ...nodes((match) => match === "exact"),
      // Its name has what was typed; what follows only resembles it.
      ...views,
      ...nodes((match) => match !== "exact"),
    ];
  });
</script>

<Dialog.Root bind:open={app.paletteOpen}>
  <Dialog.Portal>
    <Dialog.Overlay class="fixed inset-0 z-40 bg-black/45" />
    <Dialog.Content
      class="fixed top-[12vh] left-1/2 z-50 w-[92vw] max-w-2xl -translate-x-1/2 rounded-xl bg-surface p-3 shadow-xl"
    >
      <Dialog.Title class="sr-only">Go to node or view</Dialog.Title>
      <Command.Root label="Go to" shouldFilter={false}>
        <Command.Input class="w-full px-3 py-2" placeholder="ID or text" bind:value={query} />
        <Command.List aria-label="Results" class="mt-2 max-h-[50vh] overflow-auto">
          <Command.Viewport>
            {#each items as item (item.key)}
              <Command.Item
                class="flex cursor-pointer items-center gap-3 rounded-md px-3 py-1.5 aria-selected:bg-raised"
                value={item.key}
                onSelect={() => {
                  app.paletteOpen = false;
                  location.hash = item.href;
                }}
              >
                <strong>{item.title}</strong>
                {#if item.kind}<KindTag kind={item.kind} />{/if}
                <span class="min-w-0 truncate text-muted">{item.detail}</span>
              </Command.Item>
            {:else}
              <p class="p-2 text-muted">Nothing matches “{query}”.</p>
            {/each}
          </Command.Viewport>
        </Command.List>
      </Command.Root>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
