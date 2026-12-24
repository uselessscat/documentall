import { MultiDirectedGraph } from "graphology";
import forceAtlas2 from "graphology-layout-forceatlas2";

export interface LayoutInput {
  nodes: string[];
  /** Pairs of indexes into `nodes`. */
  edges: [number, number][];
}

export type Positions = [number, number][];

/** Deterministic layout: fixed initial positions and iteration count. */
export function computeLayout({ nodes, edges }: LayoutInput): Positions {
  const graph = new MultiDirectedGraph();
  // Golden-angle spiral: evenly spread, never symmetric, no randomness.
  nodes.forEach((_, index) => {
    const radius = Math.sqrt(index + 0.5);
    const angle = index * 2.399963;
    graph.addNode(index, { x: radius * Math.cos(angle), y: radius * Math.sin(angle) });
  });
  for (const [source, target] of edges) graph.addEdge(source, target);
  if (nodes.length > 1) {
    forceAtlas2.assign(graph, {
      iterations: nodes.length > 300 ? 150 : 300,
      settings: { ...forceAtlas2.inferSettings(graph), gravity: 1, scalingRatio: 8 },
    });
  }
  return nodes.map((_, index) => {
    const { x, y } = graph.getNodeAttributes(index);
    return [x as number, y as number];
  });
}
