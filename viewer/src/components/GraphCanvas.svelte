<script lang="ts">
  import { untrack } from "svelte";
  import type { Model } from "../lib/app.svelte";
  import { edgeColor } from "../lib/presentation/colors";
  import { FADE } from "../lib/exploration/fade";
  import { FILE, layerOf } from "../lib/model/ids";
  import { edgeLabel } from "../lib/model/graph";
  import type { Follow } from "../lib/canvas/geometry";
  import { forceLayout, liveForces } from "../lib/canvas/force-layout";
  import { widthsOfNames } from "../lib/canvas/names";
  import { renames } from "../lib/session/model";
  import type { GraphView } from "../lib/exploration/workspace";
  import Canvas, { type Edge, type Item, type Point } from "./Canvas.svelte";
  import GraphEdge from "./GraphEdge.svelte";
  import GraphNode, { provideWidths } from "./GraphNode.svelte";

  let {
    model,
    view,
    visits,
    drawing,
    onedge,
  }: {
    model: Model;
    view: GraphView;
    /** Grows when a node is visited, also when it is the same one. */
    visits: number;
    /** Another value is another drawing: everything is laid out again. */
    drawing: string;
    onedge: (edge: string) => void;
  } = $props();

  const nodeTypes = { symbol: GraphNode };
  const edgeTypes = { relation: GraphEdge };
  const DIMMED = 0.15;

  const graph = $derived(model.world.graph);
  const selection = $derived(view.selection);
  const focus = $derived(view.focus ?? null);
  /** Types and folders grow with what they hold. */
  function radius(id: string): number {
    const own = 8 + 3 * Math.log10(Math.max(1, model.world.elements.get(id)?.count ?? 1));
    return id === view.focus ? Math.max(13, own) : own;
  }
  const radii = $derived(new Map(selection.nodes.map((id) => [id, radius(id)])));

  // What is on screen is where the next drawing starts, unless it is another one.
  let known = new Map<string, Point>();
  let fixed = new Set<string>();
  /** Ends of the lines on screen, to distinguish growth from a visit. */
  let lines: [string, string][] = [];
  /** Model whose IDs those places use. */
  let placed = untrack(() => model);
  const subject = $derived(drawing);
  let drawn = "";
  let previousFocus: string | null = null;
  /** A node with another name is still in its place. */
  function followNames() {
    if (placed === model) return;
    const names = renames(placed, model);
    placed = model;
    if (names.size === 0) return;
    const now = (id: string) => names.get(id) ?? id;
    known = new Map([...known].map(([id, point]) => [now(id), point]));
    fixed = new Set([...fixed].map(now));
    lines = lines.map(([a, b]) => [now(a), now(b)]);
    if (previousFocus !== null) previousFocus = now(previousFocus);
  }
  const layout = $derived.by(() => {
    followNames();
    const before = known;
    const edges = selection.edges.map((key) => graph.extremities(key));
    const again = subject !== drawn;
    if (again) fixed.clear();
    known = forceLayout(
      selection.nodes,
      edges,
      again ? { focus, radii } : { known: before, fixed, drawn: lines, focus, previousFocus, radii },
    );
    lines = edges;
    drawn = subject;
    previousFocus = focus;
    return { places: known, before, edges };
  });

  const opacity = (id: string) => {
    if (view.highlight && !view.highlight.nodes.has(id)) return DIMMED;
    return FADE[view.fade?.get(id) ?? 0] ?? 1;
  };
  function label(id: string): string {
    const element = model.world.elements.get(id);
    return element?.count === undefined ? id : `${element.name} (${element.count})`;
  }

  /** What was opened has a name that is read from afar. */
  const first = (id: string) => id === view.focus || (view.named?.has(id) ?? false);
  const pen = document.createElement("canvas").getContext("2d");
  function widthOf(id: string): number {
    if (!pen) return 0;
    pen.font = `${id === view.focus ? 650 : 400} 10.5px system-ui, sans-serif`;
    return pen.measureText(label(id)).width + 12;
  }
  let zoom = $state(1);
  /** Grows each time that nodes come to rest somewhere else. */
  let rests = $state(0);
  // By steps, and with the least zoom of each: with more, there is more room.
  const step = $derived(2 ** (Math.floor(4 * Math.log2(zoom)) / 4));
  const widths = $derived.by(() => {
    void rests;
    // The selected one, what was opened, and then what holds more.
    const rank = (id: string) => (id === view.focus ? 2 : first(id) ? 1 : 0);
    const nodes = selection.nodes.map((id) => ({
      id,
      ...(layout.places.get(id) ?? { x: 0, y: 0 }),
      radius: radius(id),
      width: widthOf(id),
      first: first(id),
    }));
    nodes.sort((a, b) => rank(b.id) - rank(a.id) || b.radius - a.radius);
    return widthsOfNames(nodes, step);
  });
  provideWidths(() => widths);

  const items = $derived.by(() => {
    const { places, before, edges } = layout;
    // A new node grows out of the one that brought it.
    const origins = new Map<string, Point>();
    for (const [a, b] of edges) {
      for (const [id, other] of [[a, b], [b, a]] as const) {
        const place = before.get(other);
        if (place && !before.has(id) && !origins.has(id)) origins.set(id, place);
      }
    }
    return selection.nodes.map((id): Item => ({
      id,
      overhang: first(id) ? widthOf(id) / 2 : 0,
      type: "symbol",
      origin: [0.5, 0.5],
      position: places.get(id) ?? { x: 0, y: 0 },
      from: origins.get(id),
      initialWidth: 2 * radius(id),
      initialHeight: 2 * radius(id),
      data: {
        kind: graph.getNodeAttribute(id, "kind"),
        label: label(id),
        radius: radius(id),
        opacity: opacity(id),
        focus: id === view.focus,
        first: first(id),
        lit: view.highlight?.nodes.has(id) ?? false,
      },
    }));
  });

  const edges = $derived.by(() => {
    const named = selection.edges.length <= 40;
    const parallel = new Map<string, number>();
    return selection.edges.map((key): Edge => {
      const [source, target] = graph.extremities(key);
      const attributes = graph.getEdgeAttributes(key);
      const pair = [source, target].sort().join("\n");
      const index = parallel.get(pair) ?? 0;
      parallel.set(pair, index + 1);
      const lit = view.highlight?.edges.has(key) ?? false;
      const dimmed = view.highlight ? !lit : false;
      return {
        id: key,
        source,
        target,
        type: "relation",
        markerEnd: { type: "arrowclosed", color: edgeColor(model.edgeTypes, attributes), width: 14, height: 14 },
        data: {
          color: edgeColor(model.edgeTypes, attributes),
          dashed: attributes.type === "ref",
          label: named && attributes.type === "ref" ? edgeLabel(attributes) : "",
          opacity: dimmed ? DIMMED : Math.max(opacity(source), opacity(target)),
          lit,
          // Parallel relations bend apart: 0, 1, -1, 2...
          bend: (index % 2 === 0 ? -1 : 1) * Math.ceil(index / 2) * 26 * (source < target ? 1 : -1),
          from: radius(source),
          to: radius(target),
        },
      };
    });
  });

  const follow = $derived.by((): Follow | null => {
    const { focus, following: mode } = view;
    if (!focus) return null;
    const linked = selection.edges.map((key) => graph.extremities(key)).filter((ends) => ends.includes(focus));
    return { id: focus, mode, visit: visits, around: [...new Set(linked.flat())] };
  });

  function place(places: ReadonlyMap<string, Point>) {
    for (const [id, position] of places) known.set(id, position);
  }
</script>

<div class="graph" data-nodes={selection.nodes.length} data-edges={selection.edges.length}>
  <Canvas
    bind:zoom
    {items}
    {edges}
    {nodeTypes}
    {edgeTypes}
    label={view.label}
    draggable
    forces={(places, heat) => liveForces(places, layout.edges, { fixed, heat, focus, radii })}
    onopen={view.onopen}
    onremove={view.onremove}
    {onedge}
    onplace={place}
    onpin={(id) => fixed.add(id)}
    onrest={() => (rests += 1)}
    onrearrange={() => fixed.clear()}
    overview
    {follow}
  />
</div>
