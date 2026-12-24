<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { exploreBoxes } from "../lib/boxes";
  import { fadeStep } from "../lib/colors";
  import { narrow, shownGraph, topIds } from "../lib/explorer";
  import { applyFilters, filtersFromParams, isFiltering, matchingIds } from "../lib/filters";
  import type { GraphView } from "../lib/workspace";
  import CreateNode from "../components/CreateNode.svelte";
  import Workspace from "../components/Workspace.svelte";

  let { model }: { model: Model } = $props();

  const CAP = 150;
  let creating = $state(false);

  const filters = $derived(filtersFromParams(app.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const filtering = $derived(isFiltering(filters));
  const asked = $derived(JSON.stringify(filters));
  // The first column is what the filters ask for, else where everything starts.
  const roots = $derived(
    filtering
      ? matchingIds(model.world, filters, matches, app.explorer.layers)
      : topIds(model.world, app.explorer.layers),
  );
  // What was open before filtering waits; an address with both shows both.
  let arriving = app.route.name === "node";
  const since = $derived.by(() => {
    void asked;
    const visits = untrack(() => app.explorer.visits);
    const from = arriving ? visits - 1 : visits;
    arriving = false;
    return from;
  });
  const explorer = $derived(filtering ? narrow(app.explorer, roots, since) : app.explorer);
  const boxes = $derived(exploreBoxes(model.world, explorer, roots));
  const missing = $derived(
    app.route.name === "node" && !model.world.elements.has(app.route.id) ? app.route.id : null,
  );
  const shown = $derived(shownGraph(model.world, explorer, boxes, CAP));
  const current = $derived(boxes.find((box) => box.type === "element" && box.current));
  const focus = $derived(shown.ages.keys().next().value ?? null);
  const view = $derived<GraphView>({
    label: focus ? `Relations around ${model.world.elements.get(focus)?.name}` : "Relations",
    selection: shown,
    fade: new Map([...shown.ages].map(([id, age]) => [id, fadeStep(age)])),
    focus,
    named: new Set([...shown.ages.keys(), ...(filtering ? roots : [])]),
    // Something already listed opens where it is.
    onopen: (id) => app.openNode(id, boxes.find((box) => box.type === "element" && box.id === id)?.key),
    onremove: (id) => app.closeNode(id),
  });
</script>

<Workspace
  {model}
  title="Explore"
  count={matches.length}
  bind:exploration={app.explorer}
  {boxes}
  {view}
  reveal={current?.key ?? null}
  start={asked}
  onopen={(id, key) => app.openNode(id, key)}
  onclose={(id) => app.closeNode(id)}
  onrestart={() => app.restart()}
>
  {#snippet tools()}
    {#if app.canEdit}
      <button aria-pressed={creating} onclick={() => (creating = !creating)}>New document</button>
    {/if}
    {#if shown.truncated}<span class="muted">Graph limited to {CAP} nodes</span>{/if}
  {/snippet}
  {#snippet notice()}
    {#if creating && app.canEdit}<CreateNode {model} onclose={() => (creating = false)} />{/if}
    {#if missing}
      <p class="banner" role="alert">{missing} is not in this model. It may have been renamed or deleted.</p>
    {/if}
  {/snippet}
</Workspace>
