// Which nodes the profile lets exist, and where.

import type { Bundle } from "../model/bundle";
import { accepts } from "../model/kinds";
import { ancestors } from "../model/nodes";
import type { ModelNode, Profile } from "../model/types";
import type { Op } from "./change";

/** Types that can be created inside `parent` or, without it, as a document. */
export function creatableKinds(profile: Profile, parent: ModelNode | null): string[] {
  const { types } = profile;
  if (!parent) return Object.keys(types).filter((kind) => !types[kind]?.owner);
  const allowed = types[parent.type]?.children ?? [];
  if (allowed.includes("*")) return Object.keys(types);
  // A local type of another one cannot be used here, whatever it is composed from.
  const composed = Object.keys(types).filter(
    (kind) => !allowed.includes(kind) && !types[kind]?.owner && accepts(profile, allowed, kind),
  );
  return [...allowed, ...composed];
}

/** Why a new node cannot have this ID; empty when it can. */
export function idProblem(bundle: Bundle, id: string): string {
  if (id === "") return "An ID is required";
  if (!/^[A-Za-z0-9.-][A-Za-z0-9_.-]*$/.test(id)) return "Use letters, digits, dots, dashes and underscores";
  return bundle.byId.has(id) ? `${id} already exists` : "";
}

/** Whether `node` can be moved inside `parent`. */
export function canHold(bundle: Bundle, parent: ModelNode, node: ModelNode): boolean {
  const children = bundle.profile.types[parent.type]?.children ?? [];
  return (
    parent.id !== node.id &&
    accepts(bundle.profile, children, node.type) &&
    !ancestors(bundle, parent).some(({ id }) => id === node.id)
  );
}

/** `place` is `start`, `end` or `after:<ID>`. */
export function moveOp(id: string, parent: string, place: string, external = false): Op {
  const move = { op: "move" as const, id, parent, ...(external && { external }) };
  if (place === "start" || place === "end") return { ...move, position: place };
  return { ...move, after: place.slice("after:".length) };
}
