<script lang="ts">
  // The frame every open card shares, whatever it is about.
  import { setContext, type Snippet } from "svelte";
  import { app } from "../../lib/app.svelte";
  import type { Element } from "../../lib/model/world";
  import CopyButton from "../ui/CopyButton.svelte";
  import KindTag from "../ui/KindTag.svelte";
  import { VIEW_ICONS } from "../../lib/navigation/menu";
  import { nodeHref, viewHref, type ViewName } from "../../lib/navigation/router";

  let {
    element,
    name,
    copy = name,
    markdown,
    via,
    controls,
    alerts,
    children,
  }: {
    element: Element;
    /** What identifies it. */
    name: string;
    /** What is worth copying, when it is more than its name. */
    copy?: string;
    markdown: string;
    /** How it is reached, in a trace. */
    via?: string | undefined;
    controls: Snippet;
    /** What needs attention, and nothing else. */
    alerts: Snippet;
    children: Snippet;
  } = $props();

  setContext("card", () => element.id);

  const view = $derived<ViewName>(app.navigator.route.name === "node" ? "explore" : app.navigator.route.view);
  const views = $derived([
    { view: "explore" as const, label: "Explore", icon: VIEW_ICONS.explore, href: nodeHref(element.id) },
    {
      view: "trace" as const,
      label: "Traceability",
      icon: VIEW_ICONS.trace,
      href: viewHref("trace", { from: element.id }),
    },
    { view: "table" as const, label: "Table", icon: VIEW_ICONS.table, href: viewHref("table", { open: element.id }) },
  ]);
  const targets = $derived(views.filter((destination) => destination.view !== view));
</script>

<article class="card full nowheel" data-testid="node-card" data-id={element.id}>
  <!-- The first line moves the canvas; everything below is for reading. -->
  <header class="bar">
    <div class="row">
      <KindTag kind={element.kind} />
      <h2 class="id nopan text-base">{name}</h2>
      <CopyButton text={copy} label={`Copy ID ${name}`} />
      {@render alerts()}
    </div>
    <div class="flex items-center">
      {#each targets as { view: destination, label, icon: Icon, href } (destination)}
        <a class="icon" {href} aria-label={`Open in ${label}`} title={`Open in ${label}`}>
          <Icon size={14} strokeWidth={1.5} aria-hidden="true" />
        </a>
      {/each}
      <CopyButton text={markdown} label="Copy card as Markdown" />
      {@render controls()}
    </div>
  </header>
  <div class="body nopan flex flex-col gap-4 px-4 pt-3 pb-5">
    {#if via}<p class="text-sm text-muted">{via}</p>{/if}
    {@render children()}
  </div>
</article>
