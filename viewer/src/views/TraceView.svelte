<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { traceBoxes } from "../lib/boxes";
  import { depthStep } from "../lib/colors";
  import { layerOf, pathId, typeId } from "../lib/elements";
  import { close as closeElement, EMPTY, visit } from "../lib/explorer";
  import { applyFilters, filtersFromParams, isFiltering, matchingIds } from "../lib/filters";
  import { pathTo, trace, type Direction, type Selection, type TraceStep } from "../lib/graph";
  import type { GraphView } from "../lib/workspace";
  import RefLink from "../components/RefLink.svelte";
  import RefPicker from "../components/RefPicker.svelte";
  import Workspace from "../components/Workspace.svelte";

  let { model }: { model: Model } = $props();

  const CAP = 150;
  const MAX_EDGES = 600;
  const params = $derived(app.route.params);
  const direction = $derived((params.get("direction") ?? "both") as Direction);
  const depth = $derived(Math.min(8, Math.max(1, Number(params.get("depth")) || 2)));
  // Default start: the best connected node tells the most.
  const fallback = $derived(
    model.nodes.reduce(
      (best, node) => (best === "" || model.graph.degree(node.id) > model.graph.degree(best) ? node.id : best),
      "",
    ),
  );
  const asked = $derived(params.get("from") ?? fallback);
  // When its layer is hidden, its type or its file stands for it.
  const start = $derived.by(() => {
    const standing = [asked, fallback].flatMap((id) => {
      const node = model.byId.get(id);
      return node ? [id, typeId(node.kind), pathId(node.file)] : [id];
    });
    const visible = standing.find((id) => model.world.elements.has(id) && app.tracer.layers.has(layerOf(id)));
    return visible ?? model.world.tops.folders[0] ?? asked;
  });
  let typed = $derived(asked);
  const goal = $derived(params.get("to"));

  const filters = $derived(filtersFromParams(params));
  const matches = $derived(applyFilters(model, model.search, filters));
  const steps = $derived.by(() => {
    const { closed, layers } = app.tracer;
    const accepts = (id: string) => layers.has(layerOf(id)) && !closed.has(id);
    const reached = trace(model.world.graph, start, { depth, direction, accepts });
    if (!isFiltering(filters)) {
      return { only: null, reached: reached.size, nearest: new Map([...reached].slice(0, CAP)) };
    }
    // The filters choose among what is reached; the way to it stays.
    const wanted = new Set(matchingIds(model.world, filters, matches, layers));
    const found = [...reached.keys()].filter((id) => wanted.has(id));
    const only = new Set(found.slice(0, CAP));
    const way = new Set([start]);
    for (const id of only) for (const step of pathTo(reached, id)) way.add(step.id);
    return { only, reached: found.length, nearest: new Map([...reached].filter(([id]) => way.has(id))) };
  });
  const truncated = $derived(steps.reached > (steps.only ?? steps.nearest).size);
  const path = $derived(goal ? pathTo(steps.nearest, goal) : []);
  const onPath = $derived(new Set(path.length > 1 ? path.map((step) => step.id) : []));

  const selection = $derived.by((): Selection => {
    const { nearest } = steps;
    // The links that led to each node come first; the rest fill the limit.
    const edges = new Set([...nearest.values()].flatMap((step) => step.edge ?? []));
    for (const id of nearest.keys()) {
      model.world.graph.forEachOutEdge(id, (key, _attributes, _source, target) => {
        if (nearest.has(target) && edges.size < MAX_EDGES) edges.add(key);
      });
    }
    return { nodes: [...nearest.keys()], edges: [...edges], truncated };
  });

  /** How a step reads from the previous one, e.g. `derives from →`. */
  function via({ edge, id }: TraceStep): string {
    if (!edge) return "";
    const attributes = model.world.graph.getEdgeAttributes(edge);
    const name = attributes.role ?? attributes.field;
    const text =
      model.world.graph.target(edge) === id
        ? `${name} →`
        : attributes.inverse
          ? `${attributes.inverse} →`
          : `← ${name}`;
    return text.replaceAll("_", " ");
  }

  const away = ({ depth: count }: TraceStep) => (count === 0 ? "" : `${count} ${count === 1 ? "step" : "steps"} away`);
  const boxes = $derived(
    traceBoxes(steps.nearest, app.tracer, { path: onPath, via: steps.only ? away : via, only: steps.only }),
  );
  const view = $derived<GraphView>({
    label: `Trace from ${start}`,
    selection,
    focus: goal && steps.nearest.has(goal) ? goal : start,
    named: new Set([start, ...onPath, ...app.tracer.history]),
    fade: new Map([...steps.nearest.values()].map((step) => [step.id, depthStep(step.depth)])),
    highlight:
      path.length > 1 ? { nodes: onPath, edges: new Set(path.flatMap((step) => step.edge ?? [])) } : null,
    onopen: open,
    onremove: close,
  });
  const reveal = $derived(
    (boxes.find((box) => box.type === "element" && box.current) ??
      boxes.find((box) => box.type === "element" && box.id === start))?.key ?? null,
  );

  function open(id: string) {
    app.tracer = visit(app.tracer, model.world, id);
    app.setParams({ to: id === start ? null : id });
  }
  function close(id: string) {
    if (id === start) return;
    app.tracer = closeElement(app.tracer, id);
    if (id === goal) app.setParams({ to: null });
  }
  function restart() {
    app.tracer = { ...EMPTY, layers: app.tracer.layers };
    app.setParams({ to: null });
  }
  $effect(() => {
    if (typed === asked || !model.world.elements.has(typed)) return;
    app.setParams({ from: typed, to: null });
  });
  // Another start is another trace, and its layer has to be visible.
  $effect(() => {
    const id = asked;
    if (app.tracedFrom === id) return;
    app.tracedFrom = id;
    untrack(() => {
      const known = model.world.elements.has(id) ? [layerOf(id)] : [];
      app.tracer = { ...EMPTY, layers: new Set([...app.tracer.layers, ...known]) };
    });
  });
  // The address says what is open: links and the back button only change it.
  $effect(() => {
    const id = goal;
    untrack(() => {
      if (id && app.tracer.history[0] !== id && steps.nearest.has(id)) app.tracer = visit(app.tracer, model.world, id);
    });
  });
  $effect(() => {
    app.traced = new Set(steps.nearest.keys());
  });
</script>

<Workspace
  {model}
  title="Traceability"
  count={matches.length}
  bind:exploration={app.tracer}
  {boxes}
  {view}
  {reveal}
  start={JSON.stringify([model.byId.get(asked)?.nid ?? asked, filters])}
  onopen={open}
  onclose={close}
  onrestart={restart}
>
  {#snippet tools()}
    <div class="inline-field">From <RefPicker {model} label="Start node" bind:value={typed} accepts={() => true} /></div>
    <label>
      Direction
      <select value={direction} onchange={(event) => app.setParams({ direction: event.currentTarget.value })}>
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
        onchange={(event) => app.setParams({ depth: event.currentTarget.value })}
      />
    </label>
    <span class="muted" role="status">
      {steps.reached} reached{truncated ? `, nearest ${CAP} shown` : ""}
    </span>
  {/snippet}
  {#snippet notice()}
    {#if path.length > 1}
      <p class="chain" data-testid="chain">
        {#each path as step (step.id)}
          {#if step.edge}<span class="muted">{via(step)}</span>{/if}
          <RefLink id={step.id} />
        {/each}
        <button class="quiet" onclick={() => app.setParams({ to: null })}>Clear path</button>
      </p>
    {/if}
  {/snippet}
</Workspace>
