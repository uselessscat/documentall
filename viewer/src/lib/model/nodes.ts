import type { Bundle } from "./bundle";
import type { FieldValue, ModelNode, Value } from "./types";

/** What a value says: its text or, for a reference, the ID that it points to. */
export const textOf = (value: Value): string => (value.kind === "ref" ? value.id : value.value);

export function fieldValue(node: ModelNode, name: string): string | undefined {
  const found = node.fields.find(({ field }) => field === name);
  return found && textOf(found.value);
}

/** What a field of a node says now; `null` when it is no longer there. */
export function readField(
  bundle: Bundle,
  asked: { id: string; field: string } | null,
): { node: ModelNode; field: string; values: FieldValue[] } | null {
  const node = asked && bundle.byId.get(asked.id);
  if (!node) return null;
  const { field } = asked;
  const values = node.fields.filter((value) => value.field === field);
  return values.length > 0 ? { node, field, values } : null;
}

/** Containment path from the document root down to the node's parent. */
export function ancestors(bundle: Bundle, node: ModelNode): ModelNode[] {
  const path: ModelNode[] = [];
  const seen = new Set([node.id]);
  let parent = node.parent;
  while (parent && !seen.has(parent)) {
    seen.add(parent);
    const current = bundle.byId.get(parent);
    if (!current) break;
    path.unshift(current);
    parent = current.parent;
  }
  return path;
}

/** Everything inside a node, in document order. */
export function descendants(bundle: Bundle, node: ModelNode): ModelNode[] {
  const out: ModelNode[] = [];
  const pending = [...node.children];
  while (pending.length > 0) {
    const child = bundle.byId.get(pending.shift() ?? "");
    if (!child) continue;
    out.push(child);
    pending.unshift(...child.children);
  }
  return out;
}
