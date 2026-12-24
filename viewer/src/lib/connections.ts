import type { Bundle } from "./bundle";
import { edgeType, type SemanticGraph } from "./graph";

/** How the nodes of one type relate to those of another. */
export interface Connection {
  from: string;
  to: string;
  names: string[];
  /** Source ID -> target IDs. */
  links: Map<string, string[]>;
  fromTotal: number;
  toTotal: number;
  /** Nodes of each side that take no part in any of these relations. */
  fromMissing: string[];
  toMissing: string[];
}

/** One entry per pair of types that has at least one relation in the model. */
export function connections(bundle: Bundle, graph: SemanticGraph): Connection[] {
  const byKind = new Map<string, string[]>();
  for (const node of bundle.nodes) {
    const ids = byKind.get(node.kind);
    if (ids) ids.push(node.id);
    else byKind.set(node.kind, [node.id]);
  }
  const pairs = new Map<string, { from: string; to: string; names: Set<string>; links: Map<string, Set<string>> }>();
  graph.forEachEdge((_key, attributes, source, target, sourceNode, targetNode) => {
    const key = `${sourceNode.kind} ${targetNode.kind}`;
    let pair = pairs.get(key);
    if (!pair) {
      pair = { from: sourceNode.kind, to: targetNode.kind, names: new Set(), links: new Map() };
      pairs.set(key, pair);
    }
    pair.names.add(edgeType(attributes));
    const targets = pair.links.get(source);
    if (targets) targets.add(target);
    else pair.links.set(source, new Set([target]));
  });
  return [...pairs.values()].map(({ from, to, names, links }) => {
    const reached = new Set([...links.values()].flatMap((targets) => [...targets]));
    const sources = byKind.get(from) ?? [];
    const targets = byKind.get(to) ?? [];
    return {
      from,
      to,
      names: [...names].sort(),
      links: new Map([...links].map(([id, set]) => [id, [...set]])),
      fromTotal: sources.length,
      toTotal: targets.length,
      fromMissing: sources.filter((id) => !links.has(id)),
      toMissing: targets.filter((id) => !reached.has(id)),
    };
  });
}
