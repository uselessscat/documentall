import type { Selection } from "../model/graph";
import { layerOf } from "../model/ids";
import type { World } from "../model/world";
import type { Box } from "./boxes";
import { idsOf, type Exploration } from "./explorer";

export interface Shown extends Selection {
  /** Visits since each opened element: 0 is the current one. */
  ages: Map<string, number>;
}

/**
 * The graph next to `boxes`: the same elements, plus what the open ones are
 * linked to. When there is no room, the oldest are dropped first, and what was
 * opened stays before its surroundings.
 */
export function shownGraph(world: World, state: Exploration, boxes: readonly Box[], cap: number): Shown {
  const { graph } = world;
  const visible = (id: string) => state.layers.has(layerOf(id)) && !state.closed.has(id);
  const ages = new Map<string, number>();
  for (const id of state.history) if (graph.hasNode(id) && visible(id)) ages.set(id, ages.size);

  const nodes = new Set<string>();
  let truncated = false;
  const add = (id: string) => {
    if (nodes.has(id)) return;
    if (nodes.size >= cap) truncated = true;
    else nodes.add(id);
  };
  for (const id of ages.keys()) add(id);
  const listed = new Set<string>();
  /** Boxes that hang from each other keep their line. */
  const joined = new Set<string>();
  for (const box of boxes) {
    if (box.type === "more") continue;
    listed.add(box.id);
    joined.add(`${idsOf(box.parent).at(-1) ?? ""} ${box.id}`);
    add(box.id);
  }
  for (const id of ages.keys()) {
    if (state.folded.has(id)) continue;
    graph.forEachEdge(id, (_key, attributes, source, target) => {
      const other = source === id ? target : source;
      // Of what it holds, the graph has what the box lists: no more.
      if (attributes.type === "contains" && source === id && !listed.has(other)) return;
      if (visible(other)) add(other);
    });
  }
  const edges: string[] = [];
  for (const id of nodes) {
    // Links between two that were never opened are noise until one is.
    graph.forEachOutEdge(id, (key, attributes, _source, target) => {
      if (!nodes.has(target)) return;
      const open = ages.has(id) || ages.has(target);
      if (open || (attributes.type === "contains" && joined.has(`${id} ${target}`))) edges.push(key);
    });
  }
  return { nodes: [...nodes], edges, truncated, ages };
}
