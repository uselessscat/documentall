<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { exploreBoxes } from "../lib/exploration/boxes";
  import { fadeLevels } from "../lib/exploration/fade";
  import { narrow, topIds } from "../lib/exploration/explorer";
  import { shownGraph } from "../lib/exploration/surroundings";
  import { layerOf } from "../lib/model/ids";
  import { applyFilters, filtersFromParams, isFiltering, matchingIds } from "../lib/search/filters";
  import type { GraphView } from "../lib/exploration/workspace";
  import CreateNode from "../components/CreateNode.svelte";
  import Workspace from "../components/Workspace.svelte";

  let { model }: { model: Model } = $props();

  const CAP = 150;
  let creating = $state(false);

  const filters = $derived(filtersFromParams(app.navigator.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const filtering = $derived(isFiltering(filters));
  const asked = $derived(JSON.stringify(filters));
  // The first column is what the filters ask for, else where everything starts.
  const roots = $derived(
    filtering
      ? matchingIds(model.world, filters, matches, app.explorer.state.layers)
      : topIds(model.world, app.explorer.state.layers),
  );
  // What was open before filtering waits; an address with both shows both.
  let arriving = app.navigator.route.name === "node" && isFiltering(filtersFromParams(app.navigator.route.params));
  const since = $derived.by(() => {
    void asked;
    const visits = untrack(() => app.explorer.state.visits);
    const from = arriving ? visits - 1 : visits;
    arriving = false;
    return from;
  });
  const explorer = $derived(filtering ? narrow(app.explorer.state, roots, since) : app.explorer.state);
  const opened = $derived(explorer.history.filter((id) => explorer.layers.has(layerOf(id))));
  const levels = $derived(fadeLevels(app.visited.ids, opened));
  const boxes = $derived(exploreBoxes(model.world, explorer, roots, levels));
  const missing = $derived(
    app.navigator.route.name === "node" && !model.world.elements.has(app.navigator.route.id)
      ? app.navigator.route.id
      : null,
  );
  const shown = $derived(shownGraph(model.world, explorer, boxes, CAP, !filtering));
  const current = $derived(boxes.find((box) => box.type === "element" && box.current));
  const focus = $derived(shown.ages.keys().next().value ?? null);
  const view = $derived<GraphView>({
    label: focus ? `Relations around ${model.world.elements.get(focus)?.name}` : "Relations",
    selection: shown,
    fade: new Map([...shown.ages.keys()].map((id) => [id, levels.get(id) ?? 0])),
    focus,
    following: "fit",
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
  bind:exploration={app.explorer.state}
  {levels}
  current={opened[0]}
  {boxes}
  {view}
  reveal={current?.key ?? null}
  start={asked}
  onopen={(id, key) => app.openNode(id, key)}
  onclose={(id) => app.closeNode(id)}
  onrestart={() => app.restart()}
>
  {#snippet tools()}
    {#if app.source.canEdit}
      <button aria-pressed={creating} onclick={() => (creating = !creating)}>New document</button>
    {/if}
    {#if shown.truncated}<span class="text-muted">Graph limited to {CAP} nodes</span>{/if}
  {/snippet}
  {#snippet notice()}
    {#if creating && app.source.canEdit}<CreateNode {model} onclose={() => (creating = false)} />{/if}
    {#if missing}
      <p class="rounded-md bg-raised px-3.5 py-2.5" role="alert">
        {missing} is not in this model. It may have been renamed or deleted.
      </p>
    {/if}
  {/snippet}
</Workspace>
