import { ApiError } from "../api";
import { attention } from "../attention";
import { parseExport } from "../bundle";
import { edgeTypes, kindStyles } from "../colors";
import { buildWorld } from "../elements";
import { facets } from "../filters";
import { buildGraph } from "../graph";
import { createSearch } from "../search";
import type { Diagnostic, ModelNode } from "../types";

/** Everything derived once per export. */
export function readModel(text: string) {
  const bundle = parseExport(text);
  const graph = buildGraph(bundle);
  return {
    ...bundle,
    search: createSearch(bundle),
    graph,
    world: buildWorld(bundle, graph),
    facets: facets(bundle),
    kindStyles: kindStyles(bundle),
    edgeTypes: edgeTypes(bundle),
    attention: attention(bundle),
  };
}

export type Model = ReturnType<typeof readModel>;

/** Nodes that have another ID in `next`: old ID -> new ID, told by their `_nid`. */
export function renames(
  previous: { nodes: readonly ModelNode[] },
  next: { nodes: readonly ModelNode[] },
): Map<string, string> {
  const ids = new Map(next.nodes.map(({ nid, id }) => [nid, id]));
  return new Map(
    previous.nodes.flatMap(({ nid, id }) => {
      const now = ids.get(nid);
      return now !== undefined && now !== id ? [[id, now] as const] : [];
    }),
  );
}

export interface Failure {
  message: string;
  diagnostics: Diagnostic[];
  /** HTTP status; 0 when there was no answer. */
  status: number | null;
}

export function failureOf(error: unknown): Failure {
  if (error instanceof ApiError) {
    return { message: error.message, diagnostics: error.diagnostics, status: error.status };
  }
  return { message: error instanceof Error ? error.message : String(error), diagnostics: [], status: null };
}
