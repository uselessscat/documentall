<script lang="ts">
  import { untrack } from "svelte";
  import type { Model } from "../lib/app.svelte";
  import { edgeColor } from "../lib/presentation/colors";
  import { FADE } from "../lib/exploration/fade";
  import { FILE, layerOf } from "../lib/model/ids";
  import { edgeLabel } from "../lib/model/graph";
  import type { Follow } from "../lib/canvas/geometry";
  import { arrange, extend } from "../lib/canvas/arrange";
  import { renames } from "../lib/session/model";
  import type { GraphView } from "../lib/exploration/workspace";
  import Canvas, { type Edge, type Item, type Point } from "./Canvas.svelte";
  import GraphEdge from "./GraphEdge.svelte";
  import GraphNode from "./GraphNode.svelte";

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

  // What is on screen stays where it is; only the button moves it all.
  let known = new Map<string, Point>();
  let fixed = new Set<string>();
  /** Ends of the lines on screen: what gains one may move next to it. */
  let lines: [string, string][] = [];
  /** Model whose IDs those places use. */
  let placed = untrack(() => model);
  let round = $state(0);
  let arrangedRound = 0;
  const subject = $derived(drawing);
  let drawn = "";
  /** Types and folders are larger, and their name is always there. */
  const large = (id: string) => layerOf(id) !== "nodes" && graph.getNodeAttribute(id, "kind") !== FILE;
  const room = (id: string) => (large(id) ? 2.4 : 1);
  const named = (id: string) => id === view.focus || large(id) || (view.named?.has(id) ?? false);
  /** Pixels of a name that is always there, at about six each letter. */
  const names = (id: string) => (named(id) ? 6 * label(id).length + 4 : 0);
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
  }
  const layout = $derived.by(() => {
    followNames();
    const before = known;
    const edges = selection.edges.map((key) => graph.extremities(key));
    const again = round !== arrangedRound || subject !== drawn;
    if (again) fixed.clear();
    known = again
      ? arrange(selection.nodes, edges, room, names)
      : extend(before, selection.nodes, edges, { focus: view.focus ?? null, fixed, drawn: lines, room, names });
    lines = edges;
    arrangedRound = round;
    drawn = subject;
    return { places: known, before, edges };
  });

  const opacity = (id: string) => {
    if (view.highlight && !view.highlight.nodes.has(id)) return DIMMED;
    return FADE[view.fade?.get(id) ?? 0] ?? 1;
  };
  /** Types and folders grow with what they hold. */
  function radius(id: string): number {
    const own = 8 + 3 * Math.log10(Math.max(1, model.world.elements.get(id)?.count ?? 1));
    return id === view.focus ? Math.max(13, own) : own;
  }
  function label(id: string): string {
    const element = model.world.elements.get(id);
    return element?.count === undefined ? id : `${element.name} (${element.count})`;
  }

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
      overhang: names(id) / 2,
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
        named: named(id),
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

  function place(id: string, position: Point) {
    known.set(id, position);
    fixed.add(id);
  }
  function rearrange() {
    round += 1;
  }
</script>

<div class="graph" data-nodes={selection.nodes.length} data-edges={selection.edges.length}>
  <Canvas
    {items}
    {edges}
    {nodeTypes}
    {edgeTypes}
    label={view.label}
    draggable
    onopen={view.onopen}
    onremove={view.onremove}
    {onedge}
    onplace={place}
    onrearrange={rearrange}
    overview
    arrangement={round}
    {follow}
  />
</div>
