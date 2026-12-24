import type { Bundle } from "./bundle";
import type { FieldValue, ModelNode } from "./types";

export function fieldValue(node: ModelNode, key: string): string | undefined {
  return node.fields.find((field) => field.key === key)?.value;
}

/** What a field of a node says now; `null` when it is no longer there. */
export function readField(
  bundle: Bundle,
  asked: { id: string; field: string } | null,
): { node: ModelNode; field: string; values: FieldValue[] } | null {
  const node = asked && bundle.byId.get(asked.id);
  if (!node) return null;
  const { field } = asked;
  const values = node.fields.filter(({ key }) => key === field);
  return values.length > 0 ? { node, field, values } : null;
}

export function summary(node: ModelNode): string {
  const text =
    node.title ??
    fieldValue(node, "statement") ??
    node.fields.find((field) => field.value_kind === "prose")?.value ??
    "";
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > 180 ? `${flat.slice(0, 179)}…` : flat;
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
