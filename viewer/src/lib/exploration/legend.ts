import { edgeLabel, type Selection, type SemanticGraph } from "../model/graph";
import type { Highlight } from "./workspace";

/** What is chosen in the legend: kinds of nodes, and relations by their name. */
export interface Chosen {
  kinds: ReadonlySet<string>;
  relations: ReadonlySet<string>;
}
export const NOTHING: Chosen = { kinds: new Set(), relations: new Set() };

/**
 * What the chosen marks stand for, all together: nodes of those kinds, and
 * lines of those relations with the nodes that they join. `null` when nothing
 * on screen is chosen, and then nothing has to be dimmed.
 */
export function highlightOf(
  graph: SemanticGraph,
  selection: Pick<Selection, "nodes" | "edges">,
  { kinds, relations }: Chosen,
): Highlight | null {
  if (kinds.size === 0 && relations.size === 0) return null;
  const nodes = new Set(selection.nodes.filter((id) => kinds.has(graph.getNodeAttribute(id, "kind"))));
  const edges = new Set(selection.edges.filter((key) => relations.has(edgeLabel(graph.getEdgeAttributes(key)))));
  for (const key of edges) for (const id of graph.extremities(key)) nodes.add(id);
  return nodes.size === 0 ? null : { nodes, edges };
}
