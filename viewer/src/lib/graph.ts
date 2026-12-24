import { MultiDirectedGraph } from "graphology";
import type { Bundle } from "./bundle";
import type { Relation } from "./types";

export type EdgeAttributes =
  | { type: "contains"; field: "contains"; role: null; inverse: "part_of" }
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

/** Name used by the edge-type filters: the role when there is one. */
export function edgeType(edge: EdgeAttributes): string {
  return edge.role ?? edge.field;
}

export interface Selection {
  nodes: string[];
  edges: string[];
  /** True when a cap left matching nodes or edges out. */
  truncated: boolean;
}

export interface Caps {
  nodes: number;
  edges: number;
}

function edgesAmong(graph: SemanticGraph, nodes: Set<string>, types: Set<string> | null): string[] {
  const edges: string[] = [];
  for (const node of nodes) {
    graph.forEachOutEdge(node, (key, attributes, _source, target) => {
      if (nodes.has(target) && (!types || types.has(edgeType(attributes)))) edges.push(key);
    });
  }
  return edges;
}

/** Nodes within `hops` of `start` in either direction, nearest first. */
export function neighborhood(
  graph: SemanticGraph,
  start: string,
  hops: number,
  caps: Caps,
): Selection {
  if (!graph.hasNode(start)) return { nodes: [], edges: [], truncated: false };
  const seen = new Set([start]);
  let frontier = [start];
  let truncated = false;
  for (let hop = 0; hop < hops; hop += 1) {
    const next: string[] = [];
    for (const node of frontier) {
      for (const neighbor of graph.neighbors(node)) {
        if (seen.has(neighbor)) continue;
        if (seen.size >= caps.nodes) {
          truncated = true;
          continue;
        }
        seen.add(neighbor);
        next.push(neighbor);
      }
    }
    frontier = next;
  }
  const edges = edgesAmong(graph, seen, null);
  return {
    nodes: [...seen],
    edges: edges.slice(0, caps.edges),
    truncated: truncated || edges.length > caps.edges,
  };
}

/**
 * Bounded projection for the global graph: keeps the best connected nodes when
 * the filters still match more than the caps allow.
 */
export function selectGraph(
  graph: SemanticGraph,
  candidates: string[],
  options: { edgeTypes: Set<string> | null; minDegree: number; caps: Caps },
): Selection {
  const pool = new Set(candidates);
  const degree = new Map<string, number>();
  for (const key of edgesAmong(graph, pool, options.edgeTypes)) {
    const [source, target] = graph.extremities(key);
    degree.set(source, (degree.get(source) ?? 0) + 1);
    degree.set(target, (degree.get(target) ?? 0) + 1);
  }
  const eligible = candidates
    .filter((id) => (degree.get(id) ?? 0) >= options.minDegree)
    .sort((a, b) => (degree.get(b) ?? 0) - (degree.get(a) ?? 0) || (a < b ? -1 : 1));
  const nodes = eligible.slice(0, options.caps.nodes);
  const edges = edgesAmong(graph, new Set(nodes), options.edgeTypes);
  return {
    nodes,
    edges: edges.slice(0, options.caps.edges),
    truncated: eligible.length > nodes.length || edges.length > options.caps.edges,
  };
}

export type Direction = "both" | "out" | "in";

export interface TraceStep {
  id: string;
  depth: number;
  /** Node and edge this one was reached through; `null` for the start. */
  previous: string | null;
  edge: string | null;
}

/** Breadth-first trace: each reached node keeps one shortest path to `start`. */
export function trace(
  graph: SemanticGraph,
  start: string,
  options: { depth: number; direction: Direction; accepts: (id: string) => boolean },
): Map<string, TraceStep> {
  const steps = new Map<string, TraceStep>();
  if (!graph.hasNode(start)) return steps;
  steps.set(start, { id: start, depth: 0, previous: null, edge: null });
  // Map iteration also visits entries appended while iterating: a BFS queue.
  for (const step of steps.values()) {
    if (step.depth >= options.depth) continue;
    const visit = (edge: string, _attributes: EdgeAttributes, source: string, target: string) => {
      const next = source === step.id ? target : source;
      if (steps.has(next) || !options.accepts(next)) return;
      steps.set(next, { id: next, depth: step.depth + 1, previous: step.id, edge });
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
