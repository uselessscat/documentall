// How the card of a node groups what it says and what it is linked to.

import type { Bundle } from "../model/bundle";
import { kindLabel } from "../model/kinds";
import type { FieldValue, ModelNode, Relation, TypeDef } from "../model/types";

/** Values by field, in the order in which the type declares them. References are links. */
export function fieldGroups(node: ModelNode, type: TypeDef | undefined): [string, FieldValue[]][] {
  const shown = node.fields.filter((field) => field.value.kind !== "ref");
  const order = Object.keys(type?.fields ?? {});
  const rank = (key: string) => (order.includes(key) ? order.indexOf(key) : order.length);
  return [...Map.groupBy(shown, ({ field }) => field)].sort(([a], [b]) => rank(a) - rank(b));
}

export interface RelationGroup {
  label: string;
  hint: string;
  ids: string[];
}

function group(
  relations: readonly Relation[],
  describe: (relation: Relation) => Omit<RelationGroup, "ids">,
  end: "from" | "to",
): RelationGroup[] {
  const groups = new Map<string, RelationGroup>();
  for (const relation of relations) {
    const { label, hint } = describe(relation);
    const key = JSON.stringify([label, hint]);
    const current = groups.get(key) ?? { label, hint, ids: [] };
    current.ids.push(relation[end]);
    groups.set(key, current);
  }
  return [...groups.values()].sort((a, b) => a.label.localeCompare(b.label));
}

const written = (relation: Relation) => (relation.role ? `${relation.field} as ${relation.role}` : relation.field);

/** What a node refers to, by role, and the nodes its prose mentions. */
export function references(bundle: Bundle, id: string): RelationGroup[] {
  const groups = group(
    bundle.outgoing.get(id) ?? [],
    (relation) => ({ label: relation.role ?? relation.field, hint: relation.role ? relation.field : "" }),
    "to",
  );
  const mentions = (bundle.byId.get(id)?.mentions ?? []).map((mention) => mention.target);
  if (mentions.length > 0) groups.push({ label: "mention", hint: "free text", ids: [...new Set(mentions)] });
  return groups.sort((a, b) => a.label.localeCompare(b.label));
}

/** What refers to a node, read from its side. */
export function backlinks(bundle: Bundle, id: string): RelationGroup[] {
  return group(
    bundle.incoming.get(id) ?? [],
    (relation) => {
      const from = kindLabel(bundle.profile, bundle.byId.get(relation.from)?.type ?? "");
      return { label: `${written(relation)} (incoming)`, hint: from };
    },
    "from",
  );
}
