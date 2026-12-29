import { MultiDirectedGraph } from "graphology";
import type { Bundle } from "./bundle";
import type { Relation } from "./types";

export type EdgeAttributes =
  | {
      type: "contains";
      field: "contains" | "instance" | "defines";
      role: null;
      inverse: "part_of" | "type" | "defined_in";
    }
  | { type: "schema"; field: "composes" | "child"; role: null; inverse: "composed_by" | "allowed_in" }
  | { type: "ref"; field: string; role: string | null };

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
  for (const node of bundle.nodes) graph.mergeNode(node.id, { kind: node.type });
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

/** Edges between two nodes, in both directions. */
export function edgesBetween(graph: SemanticGraph, a: string, b: string): string[] {
  return graph.edges(a, b);
}
