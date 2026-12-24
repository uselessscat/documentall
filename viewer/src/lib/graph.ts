import { MultiDirectedGraph } from "graphology";
import type { Bundle } from "./bundle";
import { layerOf } from "./elements";
import type { Relation } from "./types";

export type EdgeAttributes =
  | { type: "contains"; field: "contains" | "instance" | "defines"; role: null; inverse: "part_of" | "type" | "defined_in" }
  | { type: "ref"; field: string; role: string | null; inverse: string | null };

export type SemanticGraph = MultiDirectedGraph<{ kind: string }, EdgeAttributes>;

export function relationKey(relation: Relation): string {
  return JSON.stringify([relation.from, relation.field, relation.role, relation.occurrence]);
}

export function containsKey(parent: string, child: string): string {
  return JSON.stringify([parent, "contains", child]);
}

/** Every node, containment edge and typed reference of the export. */
export function buildGraph(bundle: Bundle): SemanticGraph {
  const graph: SemanticGraph = new MultiDirectedGraph();
  for (const node of bundle.nodes) graph.mergeNode(node.id, { kind: node.kind });
  for (const node of bundle.nodes) {
    for (const child of node.children) {
      graph.mergeEdgeWithKey(containsKey(node.id, child), node.id, child, {
        type: "contains",
        field: "contains",
        role: null,
        inverse: "part_of",
      });
    }
  }
  for (const relation of bundle.relations) {
    if (!graph.hasNode(relation.to)) continue;
    graph.mergeEdgeWithKey(relationKey(relation), relation.from, relation.to, {
      type: "ref",
      field: relation.field,
      role: relation.role,
      inverse: relation.inverse_role,
    });
  }
  return graph;
}

export function edgeLabel(edge: EdgeAttributes): string {
  return edgeType(edge).replaceAll("_", " ");
}

/** Name of a relation: the role when there is one. */
export function edgeType(edge: EdgeAttributes): string {
  return edge.role ?? edge.field;
}

export interface Selection {
  nodes: string[];
  edges: string[];
  /** True when a cap left matching nodes or edges out. */
  truncated: boolean;
}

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

/** Edges between two nodes, in both directions. */
export function edgesBetween(graph: SemanticGraph, a: string, b: string): string[] {
  return graph.edges(a, b);
}
