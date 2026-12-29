// What a trace shows: where it starts, what it reaches and the lines between.

import type { Bundle } from "../model/bundle";
import { edgeType, type Selection, type SemanticGraph } from "../model/graph";
import { layerOf, pathId, typeId } from "../model/ids";
import { pathTo, trace, type Direction, type TraceStep } from "../model/trace";
import type { World } from "../model/world";
import type { Exploration } from "./explorer";

/** Default start: the best connected node tells the most. */
export function bestConnected(bundle: Bundle, graph: SemanticGraph): string {
  return bundle.nodes.reduce(
    (best, node) => (best === "" || graph.degree(node.id) > graph.degree(best) ? node.id : best),
    "",
  );
}

/** The first of `wanted` on screen. When its layer is hidden, its type or its file stands for it. */
export function visibleStart(
  bundle: Bundle,
  world: World,
  layers: Exploration["layers"],
  wanted: readonly string[],
): string | undefined {
  const standing = wanted.flatMap((id) => {
    const node = bundle.byId.get(id);
    return node ? [id, typeId(node.type), pathId(node.file)] : [id];
  });
  return standing.find((id) => world.elements.has(id) && layers.has(layerOf(id))) ?? world.tops.folders[0];
}

export interface Reach {
  /** With a filter, the ones that pass it. */
  only: ReadonlySet<string> | null;
  /** How many there are, also those left out by the cap. */
  reached: number;
  /** What is shown, nearest first. */
  nearest: Map<string, TraceStep>;
  truncated: boolean;
}

export function reach(
  world: World,
  { layers, closed }: Pick<Exploration, "layers" | "closed">,
  start: string,
  {
    depth,
    direction,
    wanted,
    cap,
  }: { depth: number; direction: Direction; wanted: ReadonlySet<string> | null; cap: number },
): Reach {
  const accepts = (id: string) => layers.has(layerOf(id)) && !closed.has(id);
  const steps = trace(world.graph, start, { depth, direction, accepts });
  if (!wanted) {
    const nearest = new Map([...steps].slice(0, cap));
    return { only: null, reached: steps.size, nearest, truncated: steps.size > nearest.size };
  }
  // The filters choose among what is reached; the way to it stays.
  const found = [...steps.keys()].filter((id) => wanted.has(id));
  const only = new Set(found.slice(0, cap));
  const way = new Set([start]);
  for (const id of only) for (const step of pathTo(steps, id)) way.add(step.id);
  const nearest = new Map([...steps].filter(([id]) => way.has(id)));
  return { only, reached: found.length, nearest, truncated: found.length > only.size };
}

export function reachedGraph(graph: SemanticGraph, { nearest, truncated }: Reach, maxEdges: number): Selection {
  // The links that led to each node come first; the rest fill the limit.
  const edges = new Set([...nearest.values()].flatMap((step) => step.edge ?? []));
  for (const id of nearest.keys()) {
    graph.forEachOutEdge(id, (key, _attributes, _source, target) => {
      if (nearest.has(target) && edges.size < maxEdges) edges.add(key);
    });
  }
  return { nodes: [...nearest.keys()], edges: [...edges], truncated };
}

/** How a step reads from the previous one, e.g. `derives from →`. */
export function stepLabel(graph: SemanticGraph, { edge, id }: TraceStep): string {
  if (!edge) return "";
  const edgeOf = graph.getEdgeAttributes(edge);
  const name = edgeType(edgeOf);
  const inverse = edgeOf.type === "ref" || edgeOf.type === "mention" ? "" : edgeOf.inverse;
  const text = graph.target(edge) === id ? `${name} →` : inverse ? `${inverse} →` : `← ${name}`;
  return text.replaceAll("_", " ");
}
