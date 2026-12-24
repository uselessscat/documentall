import type { FieldDef, FieldValue, ModelNode, Op, RawValue, TypeDef, ValueKind } from "./types";

export interface DraftValue {
  value: string;
  role: string;
}

/** Form state: field name -> values, at most one unless the field is `many`. */
export type Draft = Record<string, DraftValue[]>;

export function emptyValue(def: FieldDef): DraftValue {
  return { value: "", role: def.roles.length === 1 ? (def.roles[0] ?? "") : "" };
}

export function draftOf(node: ModelNode, type: TypeDef): Draft {
  const draft: Draft = {};
  for (const name of Object.keys(type.fields)) {
    draft[name] = node.fields
      .filter((field) => field.key === name)
      .map((field) => ({ value: field.value, role: field.role ?? "" }));
  }
  return draft;
}

/** Typed operation value; `original` keeps the written form when both are valid. */
export function rawValue(def: FieldDef, draft: DraftValue, original?: ValueKind): RawValue {
  switch (def.type) {
    case "ref":
      return { kind: "ref", id: draft.value.trim(), ...(draft.role ? { role: draft.role } : {}) };
    case "prose":
      return original === "string" && !draft.value.includes("\n")
        ? { kind: "string", text: draft.value }
        : { kind: "prose", text: draft.value };
    case "string":
    case "asset":
      return { kind: "string", text: draft.value };
    case "external":
      return original === "bare"
        ? { kind: "bare", value: draft.value.trim() }
        : { kind: "string", text: draft.value.trim() };
    default:
      return { kind: "bare", value: draft.value.trim() };
  }
}

function normalized(def: FieldDef, draft: DraftValue): string {
  const value = def.type === "prose" ? draft.value.replace(/\n+$/, "") : draft.value;
  return JSON.stringify([value, draft.role]);
}

const isFilled = (draft: DraftValue) => draft.value.trim() !== "";

/**
 * Operations that turn `base` into `draft`. Only fields the person changed
 * produce operations, so a draft reopened over a newer revision never reverts
 * somebody else's edits to other fields.
 */
export function fieldOps(node: ModelNode, type: TypeDef, base: Draft, draft: Draft): Op[] {
  const ops: Op[] = [];
  for (const [field, def] of Object.entries(type.fields)) {
    const before = base[field] ?? [];
    const after = (draft[field] ?? []).filter(isFilled);
    const written = node.fields.filter((value) => value.key === field);
    if (!def.many) {
      const [old] = before;
      const [next] = after;
      if (!next) {
        if (old) ops.push({ op: "remove", id: node.id, field });
      } else if (!old || normalized(def, old) !== normalized(def, next)) {
        const value = rawValue(def, next, written[0]?.value_kind);
        ops.push({ op: "set", id: node.id, field, value });
      }
      continue;
    }
    const remaining = after.map((value) => normalized(def, value));
    for (const old of before) {
      const kept = remaining.indexOf(normalized(def, old));
      if (kept >= 0) {
        remaining.splice(kept, 1);
        continue;
      }
      const original = written.find((value) => sameValue(value, old))?.value_kind;
      ops.push({ op: "remove", id: node.id, field, value: rawValue(def, old, original) });
    }
    // What is left in `remaining` has no counterpart in `base`: additions.
    for (const next of after) {
      const added = remaining.indexOf(normalized(def, next));
      if (added < 0) continue;
      remaining.splice(added, 1);
      ops.push({ op: "add", id: node.id, field, value: rawValue(def, next) });
    }
  }
  return ops;
}

function sameValue(written: FieldValue, draft: DraftValue): boolean {
  return written.value === draft.value && (written.role ?? "") === draft.role;
}

/** Where a node is created: inside a parent or as the root of a new file. */
export type Placement = { parent: string; after?: string } | { file: string };

/** `create` accepts one value per field; further `many` values follow as `add`. */
export function createOps(
  kind: string,
  id: string,
  type: TypeDef,
  draft: Draft,
  placement: Placement,
): Op[] {
  const fields: Record<string, RawValue> = {};
  const extra: Op[] = [];
  for (const [field, def] of Object.entries(type.fields)) {
    const [first, ...rest] = (draft[field] ?? []).filter(isFilled);
    if (!first) continue;
    fields[field] = rawValue(def, first);
    for (const value of rest) extra.push({ op: "add", id, field, value: rawValue(def, value) });
  }
  return [{ op: "create", type: kind, id, fields, ...placement }, ...extra];
}

export function missingRequired(type: TypeDef, draft: Draft): string[] {
  return Object.entries(type.fields)
    .filter(([name, def]) => def.required && !(draft[name] ?? []).some(isFilled))
    .map(([name]) => name);
}

export function acceptsTarget(def: FieldDef, kind: string): boolean {
  return def.targets.length === 0 || def.targets.includes("*") || def.targets.includes(kind);
}
