import { accepts } from "../model/kinds";
import type { FieldDef, FieldValue, ModelNode, Profile, TypeDef, ValueKind } from "../model/types";
import type { Op, RawValue } from "./change";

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

const texts = (values: readonly DraftValue[]) =>
  values.filter(isFilled).map(({ value, role }) => JSON.stringify([value.replace(/\n+$/, ""), role]));

/** Same values, whatever their order; rows left empty do not count. */
export function sameValues(a: readonly DraftValue[] = [], b: readonly DraftValue[] = []): boolean {
  return texts(a).sort().join() === texts(b).sort().join();
}

const sameSequence = (a: readonly DraftValue[], b: readonly DraftValue[]) => texts(a).join() === texts(b).join();

export interface Reconciled {
  /** What each field is compared with from now on. */
  base: Draft;
  /** Fields nobody touched here, with their new values. */
  updated: Draft;
  /** Fields with different changes here and on disk, with the values on disk. */
  conflicts: Draft;
}

/**
 * Three-way comparison, field by field, of the draft with what is on disk now.
 * A repeated field is one unit. Its order cannot be edited here, so another
 * order on disk is followed when nobody touched the field and is never a
 * conflict. A field in conflict keeps its base until somebody decides.
 */
export function reconcile(base: Draft, draft: Draft, current: Draft): Reconciled {
  const result: Reconciled = { base: {}, updated: {}, conflicts: {} };
  for (const field of new Set([...Object.keys(base), ...Object.keys(draft), ...Object.keys(current)])) {
    const before = base[field] ?? [];
    const now = current[field] ?? [];
    const mine = draft[field] ?? [];
    if (sameValues(mine, before)) {
      if (!sameSequence(before, now) && !sameSequence(mine, now)) result.updated[field] = structuredClone(now);
    } else if (!sameValues(before, now) && !sameValues(mine, now)) {
      result.conflicts[field] = now;
      result.base[field] = before;
      continue;
    }
    result.base[field] = now;
  }
  return result;
}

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

export function acceptsTarget(profile: Profile, def: FieldDef, kind: string): boolean {
  return def.targets.length === 0 || accepts(profile, def.targets, kind);
}
