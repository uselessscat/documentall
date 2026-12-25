import { attention } from "../model/attention";
import { indexAssets } from "../model/assets";
import { parseExport } from "../model/bundle";
import { buildGraph } from "../model/graph";
import type { ModelNode } from "../model/types";
import { buildWorld } from "../model/world";
import { edgeTypes, kindStyles } from "../presentation/colors";
import { facets } from "../search/filters";
import { createSearch } from "../search/search";

/** Everything derived once per export. */
export function readModel(text: string) {
  const bundle = parseExport(text);
  const graph = buildGraph(bundle);
  return {
    ...bundle,
    search: createSearch(bundle),
    graph,
    world: buildWorld(bundle, graph),
    assets: indexAssets(bundle.nodes),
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
