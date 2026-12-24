import type { EdgeAttributes, SemanticGraph } from "./graph";
import { layerOf } from "./ids";

export type Direction = "both" | "out" | "in";

export interface TraceStep {
  id: string;
  depth: number;
  /** Node and edge this one was reached through; `null` for the start. */
  previous: string | null;
  edge: string | null;
  /** A type or folder reached from something in it. */
  climbing: boolean;
}

/**
 * Breadth-first trace: each reached node keeps one shortest path to `start`.
 * From a node, types and folders are only climbed: sharing a type or a folder
 * does not relate two nodes.
 */
export function trace(
  graph: SemanticGraph,
  start: string,
  options: { depth: number; direction: Direction; accepts: (id: string) => boolean },
): Map<string, TraceStep> {
  const steps = new Map<string, TraceStep>();
  if (!graph.hasNode(start)) return steps;
  steps.set(start, { id: start, depth: 0, previous: null, edge: null, climbing: false });
  // Map iteration also visits entries appended while iterating: a BFS queue.
  for (const step of steps.values()) {
    if (step.depth >= options.depth) continue;
    const visit = (edge: string, attributes: EdgeAttributes, source: string, target: string) => {
      if (step.climbing && (attributes.type !== "contains" || target !== step.id)) return;
      const next = source === step.id ? target : source;
      if (steps.has(next) || !options.accepts(next)) return;
      const climbing = attributes.type === "contains" && target === step.id && layerOf(next) !== "nodes";
      steps.set(next, { id: next, depth: step.depth + 1, previous: step.id, edge, climbing });
    };
    if (options.direction !== "in") graph.forEachOutEdge(step.id, visit);
    if (options.direction !== "out") graph.forEachInEdge(step.id, visit);
  }
  return steps;
}

/** Steps from the trace start to `target`, or `[]` when it was not reached. */
export function pathTo(steps: Map<string, TraceStep>, target: string): TraceStep[] {
  const path: TraceStep[] = [];
  let step = steps.get(target);
  while (step) {
    path.unshift(step);
    step = step.previous === null ? undefined : steps.get(step.previous);
  }
  return path;
}
