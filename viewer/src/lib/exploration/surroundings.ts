import type { Selection } from "../model/graph";
import { layerOf } from "../model/ids";
import type { World } from "../model/world";
import type { Box } from "./boxes";
import { idsOf, type Exploration } from "./explorer";

export interface Shown extends Selection {
  /** Visits since each opened element: 0 is the current one. */
  ages: Map<string, number>;
}

/** What the graph adds around the listed boxes. */
export type GraphScope =
  /** What was opened, its neighbors and the connected types. */
  | "full"
  /** Only the listed boxes, apart from schema links and lines of boxes that hang from each other. */
  | "listed"
  /** The listed boxes, with the context edges that a filter brings around its matches. */
  | "filtered";

/**
 * The graph next to `boxes`: the same elements and their schema links.
 * With `"full"`, include what has been opened, its neighbors and the
 * connected types. Open elements take precedence when space runs out.
 */
export function shownGraph(
  world: World,
  state: Exploration,
  boxes: readonly Box[],
  cap: number,
  scope: GraphScope = "full",
): Shown {
  const surroundings = scope === "full";
  const { graph } = world;
  const visible = (id: string) => state.layers.has(layerOf(id)) && !state.closed.has(id);
  const ages = new Map<string, number>();
  for (const id of state.history) if (graph.hasNode(id) && visible(id)) ages.set(id, ages.size);

  const listed = new Set<string>();
  /** Boxes that hang from each other keep their line. */
  const joined = new Set<string>();
  for (const box of boxes) {
    if (box.type !== "element" || box.closed) continue;
    listed.add(box.id);
    joined.add(`${idsOf(box.parent).at(-1) ?? ""} ${box.id}`);
  }

  const nodes = new Set<string>();
  let truncated = false;
  const add = (id: string) => {
    if (nodes.has(id)) return;
    if (nodes.size >= cap) truncated = true;
    else nodes.add(id);
  };
  for (const id of ages.keys()) if (surroundings || listed.has(id)) add(id);
  for (const id of listed) add(id);
  if (surroundings) {
    for (const id of ages.keys()) {
      if (state.folded.has(id)) continue;
      graph.forEachEdge(id, (_key, attributes, source, target) => {
        const other = source === id ? target : source;
        // Of what it holds, the graph has what the box lists: no more.
        if (attributes.type === "contains" && source === id && !listed.has(other)) return;
        if (visible(other)) add(other);
      });
    }
    // A Set iterator also visits newly added types, following the schema in both directions.
    for (const id of nodes) {
      if (layerOf(id) !== "types") continue;
      graph.forEachEdge(id, (_key, attributes, source, target) => {
        if (attributes.type !== "schema") return;
        const other = source === id ? target : source;
        if (visible(other)) add(other);
      });
    }
  }
  const edges: string[] = [];
  for (const id of nodes) {
    graph.forEachOutEdge(id, (key, attributes, _source, target) => {
      if (!nodes.has(target)) return;
      const open = ages.has(id) || ages.has(target);
      // While filtering, the listed context is connected around each match.
      const context = scope === "filtered" && listed.has(id) && listed.has(target);
      if (
        open ||
        context ||
        attributes.type === "schema" ||
        (attributes.type === "contains" && joined.has(`${id} ${target}`))
      )
        edges.push(key);
    });
  }
  return { nodes: [...nodes], edges, truncated, ages };
}
