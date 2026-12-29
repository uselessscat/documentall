<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { traceBoxes } from "../lib/exploration/boxes";
  import { depthStep } from "../lib/exploration/fade";
  import { bestConnected, reach, reachedGraph, stepLabel, visibleStart } from "../lib/exploration/tracing";
  import { applyFilters, filtersFromParams, isFiltering, matchingIds } from "../lib/search/filters";
  import { pathTo, type Direction, type TraceStep } from "../lib/model/trace";
  import { MAX_EDGES, MAX_NODES, type GraphView } from "../lib/exploration/workspace";
  import RefLink from "../components/ui/RefLink.svelte";
  import RefPicker from "../components/editing/RefPicker.svelte";
  import Workspace from "../components/Workspace.svelte";

  let { model }: { model: Model } = $props();

  const params = $derived(app.navigator.route.params);
  const direction = $derived((params.get("direction") ?? "both") as Direction);
  const depth = $derived(Math.min(8, Math.max(1, Number(params.get("depth")) || 2)));
  const fallback = $derived(bestConnected(model, model.graph));
  const asked = $derived(params.get("from") ?? fallback);
  const start = $derived(visibleStart(model, model.world, app.tracer.state.layers, [asked, fallback]) ?? asked);
  let typed = $derived(asked);
  const goal = $derived(params.get("to"));

  const filters = $derived(filtersFromParams(params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const steps = $derived.by(() => {
    const { state } = app.tracer;
    const wanted = isFiltering(filters) ? new Set(matchingIds(model.world, filters, matches, state.layers)) : null;
    return reach(model.world, state, start, { depth, direction, wanted, cap: MAX_NODES });
  });
  const path = $derived(goal ? pathTo(steps.nearest, goal) : []);
  const onPath = $derived(new Set(path.length > 1 ? path.map((step) => step.id) : []));

  const selection = $derived(reachedGraph(model.world.graph, steps, MAX_EDGES));
  const via = (step: TraceStep) => stepLabel(model.world.graph, step);
  const away = ({ depth: count }: TraceStep) => (count === 0 ? "" : `${count} ${count === 1 ? "step" : "steps"} away`);
  const boxes = $derived(
    traceBoxes(steps.nearest, app.tracer.state, { path: onPath, via: steps.only ? away : via, only: steps.only }),
  );
  const view = $derived<GraphView>({
    label: `Trace from ${start}`,
    selection,
    focus: goal && steps.nearest.has(goal) ? goal : start,
    following: "center",
    named: new Set([start, ...onPath, ...app.tracer.state.history]),
    fade: new Map([...steps.nearest.values()].map((step) => [step.id, depthStep(step.depth)])),
    highlight:
      path.length > 1 ? { nodes: onPath, edges: new Set(path.flatMap((step) => step.edge ?? [])), path: true } : null,
    onopen: open,
    onremove: close,
  });
  const reveal = $derived(
    (
      boxes.find((box) => box.type === "element" && box.current) ??
      boxes.find((box) => box.type === "element" && box.id === start)
    )?.key ?? null,
  );

  const opened = $derived([...app.tracer.state.history, start].filter((id) => !app.tracer.state.closed.has(id)));

  function open(id: string) {
    app.tracer.visit(model.world, id);
    app.navigator.setParams({ to: id === start ? null : id });
  }
  function close(id: string) {
    if (id === start) return;
    app.tracer.close(id);
    if (id === goal) app.navigator.setParams({ to: null });
  }
  function restart() {
    app.tracer.restart();
    app.navigator.setParams({ to: null });
  }
  $effect(() => {
    if (typed === asked || !model.world.elements.has(typed)) return;
    app.navigator.setParams({ from: typed, to: null });
  });
  $effect(() => {
    const id = asked;
    untrack(() => app.tracer.begin(model.world, id, params.has("from")));
  });
  // The address says what is open: links and the back button only change it.
  $effect(() => {
    const id = goal;
    untrack(() => {
      const last = app.tracer.state.history[0] === id && app.visited.ids[0] === id;
      if (id && !last && steps.nearest.has(id)) app.tracer.visit(model.world, id);
    });
  });
  $effect(() => {
    app.tracer.reached = new Set(steps.nearest.keys());
  });
</script>

<Workspace
  {model}
  title="Traceability"
  count={matches.length}
  bind:exploration={app.tracer.state}
  current={opened[0]}
  {boxes}
  {view}
  {reveal}
  start={JSON.stringify([model.byId.get(asked)?.nid ?? asked, filters])}
  extent={String(depth)}
  onopen={open}
  onclose={close}
  onrestart={restart}
>
  {#snippet tools()}
    <div class="flex w-88 max-w-full items-center gap-1.5">
      From <RefPicker {model} label="Start node" bind:value={typed} accepts={() => true} />
    </div>
    <label>
      Direction
      <select value={direction} onchange={(event) => app.navigator.setParams({ direction: event.currentTarget.value })}>
        <option value="both">Both</option>
        <option value="out">Outgoing</option>
        <option value="in">Incoming</option>
      </select>
    </label>
    <label>
      Depth
      <input
        type="number"
        min="1"
        max="8"
        value={depth}
        onchange={(event) => app.navigator.setParams({ depth: event.currentTarget.value })}
      />
    </label>
    <span class="text-muted" role="status">
      {steps.reached} reached{steps.truncated ? `, nearest ${MAX_NODES} shown` : ""}
    </span>
  {/snippet}
  {#snippet notice()}
    {#if path.length > 1}
      <p class="flex flex-wrap items-center gap-x-2.5 gap-y-1" data-testid="chain">
        {#each path as step (step.id)}
          {#if step.edge}<span class="text-muted">{via(step)}</span>{/if}
          <RefLink id={step.id} />
        {/each}
        <button class="quiet" onclick={() => app.navigator.setParams({ to: null })}>Clear path</button>
      </p>
    {/if}
  {/snippet}
</Workspace>
