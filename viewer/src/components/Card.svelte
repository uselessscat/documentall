<script lang="ts">
  // The frame every open card shares, whatever it is about.
  import { ChevronRight } from "@lucide/svelte";
  import { setContext, type Snippet } from "svelte";
  import { app } from "../lib/app.svelte";
  import type { Element } from "../lib/model/world";
  import CopyButton from "./CopyButton.svelte";
  import KindTag from "./KindTag.svelte";
  import { pathId } from "../lib/model/ids";
  import { VIEW_ICONS } from "../lib/navigation/menu";
  import { nodeHref, viewHref, type ViewName } from "../lib/navigation/router";
  import RefLink from "./RefLink.svelte";

  let {
    element,
    name,
    title,
    markdown,
    path,
    file = "",
    via,
    controls,
    badges,
    children,
  }: {
    element: Element;
    /** What identifies it and is worth copying. */
    name: string;
    title: string | null;
    markdown: string;
    /** What holds it, outermost first. */
    path: readonly string[];
    file?: string;
    /** How it is reached, in a trace. */
    via?: string | undefined;
    controls: Snippet;
    badges: Snippet;
    children: Snippet;
  } = $props();

  setContext("card", () => element.id);

  const view = $derived<ViewName>(app.navigator.route.name === "node" ? "explore" : app.navigator.route.view);
  const views = $derived([
    { view: "explore" as const, label: "Explore", icon: VIEW_ICONS.explore, href: nodeHref(element.id) },
    { view: "trace" as const, label: "Traceability", icon: VIEW_ICONS.trace, href: viewHref("trace", { from: element.id }) },
    { view: "table" as const, label: "Table", icon: VIEW_ICONS.table, href: viewHref("table", { open: element.id }) },
  ]);
  const targets = $derived(views.filter((destination) => destination.view !== view));
</script>

<article class="card full nowheel" data-testid="node-card" data-id={element.id}>
  <!-- The first line moves the canvas; everything below is for reading. -->
  <header class="row spread bar">
    <div class="row">
      <KindTag kind={element.kind} />
      <strong class="id nopan">{name}</strong>
      <CopyButton text={name} label={`Copy ID ${name}`} />
    </div>
    <div class="row tools">
      {#each targets as { view: destination, label, icon: Icon, href } (destination)}
        <a class="icon" {href} aria-label={`Open in ${label}`} title={`Open in ${label}`}>
          <Icon size={14} strokeWidth={1.5} aria-hidden="true" />
        </a>
      {/each}
      <CopyButton text={markdown} label="Copy card as Markdown" />
      {@render controls()}
    </div>
  </header>
  <div class="body nopan">
    {#if via}<p class="muted small">{via}</p>{/if}
    {#if path.length > 0 || file}
      <nav class="breadcrumbs" aria-label="Containment">
        {#each path as id, index (id)}
          {#if index > 0}<ChevronRight size={12} aria-hidden="true" />{/if} <RefLink {id} />
        {/each}
        {#if file}{#if path.length > 0}<span aria-hidden="true">·</span>{/if} <span class="path"><RefLink id={pathId(file)} label={file} /></span>{/if}
      </nav>
    {/if}
    <div class="heading">
      <h2 class={{ "visually-hidden": !title }}>{title ?? name}</h2>
      {#if title}<CopyButton text={title} label="Copy title" />{/if}
      <div class="row">{@render badges()}</div>
    </div>
    {@render children()}
  </div>
</article>
