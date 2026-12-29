// The rows of the table: nodes and, below those that are unfolded, what they are linked to.

import type { Bundle } from "../model/bundle";
import type { ModelNode } from "../model/types";

export interface Row {
  /** IDs that lead to it, with slashes. */
  path: string;
  node: ModelNode;
  /** How many rows it hangs from. */
  depth: number;
  /** How the row above is linked to it; empty in the first level. */
  relation: string;
  /** Whether it has links to show that are not above it. */
  foldable: boolean;
}

/** What a node is linked to, as its card: ID -> how, with an arrow from who refers to whom. */
export function linkedNodes(bundle: Bundle, node: ModelNode): Map<string, string[]> {
  const found = new Map<string, Set<string>>();
  const add = (id: string, name: string) => {
    if (id === node.id || !bundle.byId.has(id)) return;
    found.set(id, (found.get(id) ?? new Set()).add(name.replaceAll("_", " ")));
  };
  if (node.parent) add(node.parent, "part of");
  for (const { to, role, field } of bundle.outgoing.get(node.id) ?? []) add(to, `${role ?? field} →`);
  for (const { from, role, field } of bundle.incoming.get(node.id) ?? []) add(from, `← ${role ?? field}`);
  for (const { target } of node.mentions) add(target, "mention →");
  for (const { from } of bundle.mentionedBy.get(node.id) ?? []) add(from, "mentioned in");
  for (const child of node.children) add(child, "contains");
  return new Map([...found].map(([id, names]) => [id, [...names]]));
}

/** `nodes` and what is unfolded below them. A row does not lead back to those it hangs from. */
export function tableRows(bundle: Bundle, nodes: readonly ModelNode[], unfolded: ReadonlySet<string>): Row[] {
  const rows: Row[] = [];
  const add = (node: ModelNode, above: readonly string[], relation: string) => {
    const ids = [...above, node.id];
    const path = ids.join("/");
    const links = [...linkedNodes(bundle, node)].filter(([id]) => !above.includes(id));
    rows.push({ path, node, depth: above.length, relation, foldable: links.length > 0 });
    if (!unfolded.has(path)) return;
    for (const [id, names] of links) {
      const other = bundle.byId.get(id);
      if (other) add(other, ids, names.join(", "));
    }
  };
  for (const node of nodes) add(node, [], "");
  return rows;
}
