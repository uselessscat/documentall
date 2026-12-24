// How the card of a node groups what it says and what it is linked to.

import type { Bundle } from "../model/bundle";
import { kindLabel } from "../model/kinds";
import type { FieldValue, ModelNode, Relation, TypeDef } from "../model/types";

const LEAD = ["statement", "description"];

/** Values by field. Title and references are elsewhere in the card; statement-like prose reads first. */
export function fieldGroups(node: ModelNode, type: TypeDef | undefined): [string, FieldValue[]][] {
  const shown = node.fields.filter((field) => field.key !== "title" && field.value_kind !== "ref");
  const order = [...LEAD, ...Object.keys(type?.fields ?? {})];
  const rank = (key: string) => (order.includes(key) ? order.indexOf(key) : order.length);
  return [...Map.groupBy(shown, (field) => field.key)].sort(([a], [b]) => rank(a) - rank(b));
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

const written = (relation: Relation) =>
  relation.role ? `${relation.field} as ${relation.role}` : relation.field;

/** What a node refers to, by role. */
export function references(bundle: Bundle, id: string): RelationGroup[] {
  return group(
    bundle.outgoing.get(id) ?? [],
    (relation) => ({ label: relation.role ?? relation.field, hint: relation.role ? relation.field : "" }),
    "to",
  );
}

/** What refers to a node, read from its side when the profile names the inverse. */
export function backlinks(bundle: Bundle, id: string): RelationGroup[] {
  return group(
    bundle.incoming.get(id) ?? [],
    (relation) => {
      const from = kindLabel(bundle.profile, bundle.byId.get(relation.from)?.kind ?? "");
      return relation.inverse_role
        ? { label: relation.inverse_role, hint: `${from} · ${written(relation)}` }
        : { label: `${written(relation)} (incoming)`, hint: from };
    },
    "from",
  );
}
