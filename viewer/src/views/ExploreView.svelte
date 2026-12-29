<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { exploreBoxes, type ElementBox } from "../lib/exploration/boxes";
  import { narrow, topIds } from "../lib/exploration/explorer";
  import { shownGraph } from "../lib/exploration/surroundings";
  import { applyFilters, filtersFromParams, isFiltering, shownIds } from "../lib/search/filters";
  import { MAX_NODES, type GraphView } from "../lib/exploration/workspace";
  import CreateNode from "../components/editing/CreateNode.svelte";
  import Workspace from "../components/Workspace.svelte";

  let { model }: { model: Model } = $props();

  let creating = $state(false);

  const filters = $derived(filtersFromParams(app.navigator.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const filtering = $derived(isFiltering(filters));
  const asked = $derived(JSON.stringify(filters));
  // The first column is what the filters ask for, else where everything starts.
  const roots = $derived(
    filtering
      ? shownIds(model.world, filters, matches, app.explorer.state.layers)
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
  // While filtering, an open box lists only what the one-hop filter selected,
  // plus what was opened after filtering, such as an arriving node.
  const selected = $derived.by(() => {
    if (!filtering) return roots;
    const ids = [...roots];
    for (const [id, seen] of explorer.seen) if (seen > since && !ids.includes(id)) ids.push(id);
    return ids;
  });
  const boxes = $derived(exploreBoxes(model.world, explorer, selected, filtering ? new Set(selected) : null));
  const missing = $derived(
    app.navigator.route.name === "node" && !model.world.elements.has(app.navigator.route.id)
      ? app.navigator.route.id
      : null,
  );
  const shown = $derived(shownGraph(model.world, explorer, boxes, MAX_NODES, filtering ? "filtered" : "full"));
  const current = $derived(boxes.find((box): box is ElementBox => box.type === "element" && box.current));
  const focus = $derived(shown.ages.keys().next().value ?? null);
  const view = $derived<GraphView>({
    label: focus ? `Relations around ${model.world.elements.get(focus)?.name}` : "Relations",
    selection: shown,
    focus,
    following: "fit",
    named: new Set([...shown.ages.keys(), ...(filtering ? selected : [])]),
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
  current={current?.id}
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
    {#if shown.truncated}<span class="text-muted">Graph limited to {MAX_NODES} nodes</span>{/if}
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
